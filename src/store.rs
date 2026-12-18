//! Archivio degli account: `<CODEX_HOME>/accounts/<nome>.json`.
//!
//! Ogni file è una copia integrale di un `auth.json` di Codex. Codex ruota i
//! refresh token e riscrive `auth.json`, quindi la copia archiviata dell'account
//! attivo invecchia: prima di ogni cambio va riallineata con [`Store::sync`].

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

const LOCK_TIMEOUT: Duration = Duration::from_secs(3);

pub type Result<T> = std::result::Result<T, String>;

/// Cosa rende "lo stesso account" due file con token diversi.
#[derive(Clone, Debug, PartialEq)]
enum Identity {
    /// Lo stesso utente può avere più workspace: contano entrambi gli id.
    ChatGpt {
        account: String,
        user: String,
    },
    ApiKey(String),
    /// Formati di credenziali che non interpretiamo: uguali solo se identici.
    Other(Value),
}

struct Auth {
    raw: Vec<u8>,
    identity: Identity,
    email: Option<String>,
    plan: Option<String>,
    last_refresh: String,
}

impl Auth {
    fn parse(raw: Vec<u8>) -> Result<Self> {
        let json: Value =
            serde_json::from_slice(&raw).map_err(|_| "non è un file JSON valido".to_owned())?;
        let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);

        let tokens = &json["tokens"];
        let claims = tokens["id_token"].as_str().and_then(jwt_claims);
        let claims = claims.unwrap_or(Value::Null);
        let openai = &claims["https://api.openai.com/auth"];

        let account = text(&tokens["account_id"]).or_else(|| text(&openai["chatgpt_account_id"]));
        let identity = if let Some(account) = account {
            let user = text(&openai["chatgpt_user_id"])
                .or_else(|| text(&openai["user_id"]))
                .or_else(|| text(&claims["sub"]))
                .unwrap_or_default();
            Identity::ChatGpt { account, user }
        } else if let Some(key) = text(&json["OPENAI_API_KEY"]) {
            Identity::ApiKey(key)
        } else if json.as_object().is_some_and(|o| {
            o.iter()
                .any(|(k, v)| k != "auth_mode" && k != "last_refresh" && !v.is_null())
        }) {
            Identity::Other(json.clone())
        } else {
            return Err("non contiene credenziali Codex".to_owned());
        };

        Ok(Self {
            identity,
            email: text(&claims["email"]),
            plan: text(&openai["chatgpt_plan_type"]),
            last_refresh: text(&json["last_refresh"]).unwrap_or_default(),
            raw,
        })
    }

    fn read(path: &Path) -> Result<Self> {
        let file = path.file_name().unwrap_or_default().display();
        let raw = fs::read(path).map_err(|e| format!("{file}: {e}"))?;
        Self::parse(raw).map_err(|e| format!("{file} {e}"))
    }

    fn default_name(&self) -> String {
        match (&self.email, &self.identity) {
            (Some(email), _) => sanitize(email),
            (None, Identity::ApiKey(_)) => "API key".to_owned(),
            _ => "account".to_owned(),
        }
    }
}

/// Legge i claim senza verificare la firma: servono solo per l'etichetta.
fn jwt_claims(token: &str) -> Option<Value> {
    let payload = token.split('.').nth(1)?.trim_end_matches('=');
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()
}

/// Una riga dell'elenco.
#[derive(Debug)]
pub struct Account {
    /// Nome del file senza estensione, usato anche come identificativo.
    pub name: String,
    pub email: Option<String>,
    pub plan: Option<String>,
    pub is_api_key: bool,
    pub active: bool,
    /// Perché il file non è utilizzabile, se non lo è.
    pub error: Option<String>,
}

pub struct Store {
    home: PathBuf,
}

impl Store {
    /// Rispetta `CODEX_HOME` come fa Codex, altrimenti usa `~/.codex`.
    pub fn locate() -> Result<Self> {
        let home = match std::env::var_os("CODEX_HOME").filter(|v| !v.is_empty()) {
            Some(dir) => PathBuf::from(dir),
            None => std::env::home_dir()
                .ok_or("Cartella utente non trovata")?
                .join(".codex"),
        };
        Self::open(home)
    }

    pub fn open(home: PathBuf) -> Result<Self> {
        let store = Self { home };
        fs::create_dir_all(store.accounts_dir())
            .map_err(|e| format!("Impossibile creare {}: {e}", store.accounts_dir().display()))?;
        Ok(store)
    }

    pub fn accounts_dir(&self) -> PathBuf {
        self.home.join("accounts")
    }

    fn auth_path(&self) -> PathBuf {
        self.home.join("auth.json")
    }

    fn account_path(&self, name: &str) -> PathBuf {
        // Niente `with_extension`: i nomi contengono punti (le email).
        self.accounts_dir().join(format!("{name}.json"))
    }

    /// Stesso lock che Codex prende per ogni lettura-modifica-scrittura di `auth.json`.
    fn lock(&self) -> Result<File> {
        let path = self.home.join("auth.lock");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let deadline = Instant::now() + LOCK_TIMEOUT;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(50));
                }
                Err(TryLockError::WouldBlock) => {
                    return Err("Codex sta aggiornando le credenziali, riprova".to_owned());
                }
                Err(TryLockError::Error(e)) => return Err(format!("{}: {e}", path.display())),
            }
        }
    }

    fn active(&self) -> Result<Option<Auth>> {
        let path = self.auth_path();
        match fs::exists(&path) {
            Ok(false) => Ok(None),
            Ok(true) => Auth::read(&path).map(Some),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    fn files(&self) -> Result<Vec<(String, Result<Auth>)>> {
        let dir = self.accounts_dir();
        let fail = |e: io::Error| format!("{}: {e}", dir.display());
        let mut files = Vec::new();
        for entry in fs::read_dir(&dir).map_err(fail)? {
            let path = entry.map_err(fail)?.path();
            let is_json = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"));
            if let Some(name) = path.file_stem().and_then(|s| s.to_str())
                && is_json
                && path.is_file()
            {
                files.push((name.to_owned(), Auth::read(&path)));
            }
        }
        files.sort_by_key(|(name, _)| name.to_lowercase());
        Ok(files)
    }

    fn find(&self, identity: &Identity) -> Result<Option<(String, Auth)>> {
        Ok(self.files()?.into_iter().find_map(|(name, auth)| {
            auth.ok()
                .filter(|a| a.identity == *identity)
                .map(|a| (name, a))
        }))
    }

    pub fn list(&self) -> Result<Vec<Account>> {
        // Un `auth.json` illeggibile è segnalato da `sync`; l'elenco resta utile.
        let active = self.active().ok().flatten().map(|a| a.identity);
        Ok(self
            .files()?
            .into_iter()
            .map(|(name, auth)| match auth {
                Ok(auth) => Account {
                    active: active.as_ref() == Some(&auth.identity),
                    is_api_key: matches!(auth.identity, Identity::ApiKey(_)),
                    name,
                    email: auth.email,
                    plan: auth.plan,
                    error: None,
                },
                Err(error) => Account {
                    name,
                    email: None,
                    plan: None,
                    is_api_key: false,
                    active: false,
                    error: Some(error),
                },
            })
            .collect())
    }

    /// Copia `auth.json` nell'archivio, aggiungendo l'account se è nuovo.
    pub fn sync(&self) -> Result<()> {
        let _lock = self.lock()?;
        self.sync_locked()
    }

    fn sync_locked(&self) -> Result<()> {
        let Some(active) = self.active()? else {
            return Ok(());
        };
        let name = match self.find(&active.identity)? {
            // Formato RFC 3339 in UTC: l'ordine alfabetico è quello temporale.
            Some((_, saved))
                if saved.raw == active.raw || saved.last_refresh > active.last_refresh =>
            {
                return Ok(());
            }
            Some((name, _)) => name,
            None => self.free_name(&active.default_name()),
        };
        write_atomic(&self.account_path(&name), &active.raw)
    }

    /// Imposta l'account come `auth.json`, salvando prima quello uscente.
    pub fn activate(&self, name: &str) -> Result<()> {
        let _lock = self.lock()?;
        self.sync_locked()?;
        let auth = Auth::read(&self.account_path(name))?;
        write_atomic(&self.auth_path(), &auth.raw)
    }

    /// Archivia un `auth.json` prodotto da un nuovo login e ne restituisce il nome.
    pub fn import(&self, path: &Path) -> Result<String> {
        let auth = Auth::read(path)?;
        let _lock = self.lock()?;
        let name = match self.find(&auth.identity)? {
            Some((name, _)) => name,
            None => self.free_name(&auth.default_name()),
        };
        write_atomic(&self.account_path(&name), &auth.raw)?;
        // Nuovo login dell'account già attivo: anche Codex deve usare i token nuovi.
        if self
            .active()
            .is_ok_and(|a| a.is_some_and(|a| a.identity == auth.identity))
        {
            write_atomic(&self.auth_path(), &auth.raw)?;
        }
        Ok(name)
    }

    pub fn rename(&self, old: &str, new: &str) -> Result<()> {
        let new = sanitize(new);
        if new.is_empty() {
            return Err("Il nome non può essere vuoto".to_owned());
        }
        let target = self.account_path(&new);
        // `fs::rename` sovrascrive; cambiare solo maiuscole/minuscole è lecito.
        if new.to_lowercase() != old.to_lowercase() && target.exists() {
            return Err(format!("Esiste già un account chiamato \"{new}\""));
        }
        fs::rename(self.account_path(old), target).map_err(|e| format!("Rinomina fallita: {e}"))
    }

    pub fn delete(&self, name: &str) -> Result<()> {
        fs::remove_file(self.account_path(name)).map_err(|e| format!("Eliminazione fallita: {e}"))
    }

    fn free_name(&self, base: &str) -> String {
        (1..)
            .map(|n| match n {
                1 => base.to_owned(),
                n => format!("{base} ({n})"),
            })
            .find(|name| !self.account_path(name).exists())
            .expect("la sequenza dei nomi è infinita")
    }
}

/// Rende il testo utilizzabile come nome di file su Windows.
fn sanitize(name: &str) -> String {
    name.trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect::<String>()
        .trim_end_matches(['.', ' '])
        .to_owned()
}

/// File temporaneo e rename, così nessuno legge mai un file scritto a metà.
fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);

    let write = || -> io::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    };
    write().map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Scrittura di {} fallita: {e}", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join(".codex")).unwrap();
        (dir, store)
    }

    /// `refresh` distingue versioni successive dei token dello stesso account.
    fn chatgpt(user: &str, account: &str, refresh: u32) -> Vec<u8> {
        let claims = json!({
            "email": format!("{user}@example.com"),
            "https://api.openai.com/auth": {
                "chatgpt_user_id": user,
                "chatgpt_plan_type": "plus",
            },
        });
        let id_token = format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims.to_string()));
        json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": {
                "id_token": id_token,
                "refresh_token": format!("{user}-{refresh}"),
                "account_id": account,
            },
            "last_refresh": format!("2026-01-01T00:00:{refresh:02}Z"),
            "campo_futuro": "da conservare",
        })
        .to_string()
        .into_bytes()
    }

    fn names(store: &Store) -> Vec<(String, bool)> {
        let list = store.list().unwrap();
        list.into_iter().map(|a| (a.name, a.active)).collect()
    }

    #[test]
    fn sync_archives_the_current_login_once() {
        let (_dir, store) = store();
        store.sync().unwrap();
        assert!(names(&store).is_empty());

        fs::write(store.auth_path(), chatgpt("anna", "w1", 1)).unwrap();
        store.sync().unwrap();
        store.sync().unwrap();
        assert_eq!(names(&store), [("anna@example.com".to_owned(), true)]);
        assert_eq!(store.list().unwrap()[0].plan.as_deref(), Some("plus"));
    }

    #[test]
    fn switching_keeps_tokens_codex_rotated() {
        let (_dir, store) = store();
        fs::write(store.account_path("anna"), chatgpt("anna", "w1", 1)).unwrap();
        fs::write(store.account_path("bruno"), chatgpt("bruno", "w2", 1)).unwrap();

        store.activate("anna").unwrap();
        // Codex rinnova i token mentre "anna" è attivo.
        fs::write(store.auth_path(), chatgpt("anna", "w1", 2)).unwrap();

        store.activate("bruno").unwrap();
        assert_eq!(
            fs::read(store.auth_path()).unwrap(),
            chatgpt("bruno", "w2", 1)
        );
        store.activate("anna").unwrap();
        assert_eq!(
            fs::read(store.auth_path()).unwrap(),
            chatgpt("anna", "w1", 2)
        );
        assert_eq!(
            names(&store),
            [("anna".to_owned(), true), ("bruno".to_owned(), false)]
        );
    }

    #[test]
    fn same_user_in_two_workspaces_is_two_accounts() {
        let (_dir, store) = store();
        for account in ["w1", "w2"] {
            fs::write(store.auth_path(), chatgpt("anna", account, 1)).unwrap();
            store.sync().unwrap();
        }
        assert_eq!(
            names(&store),
            [
                ("anna@example.com".to_owned(), false),
                ("anna@example.com (2)".to_owned(), true)
            ]
        );
    }

    #[test]
    fn logging_in_again_refreshes_the_active_account() {
        let (dir, store) = store();
        fs::write(store.auth_path(), chatgpt("anna", "w1", 1)).unwrap();
        store.sync().unwrap();

        let login = dir.path().join("login.json");
        fs::write(&login, chatgpt("anna", "w1", 5)).unwrap();
        assert_eq!(store.import(&login).unwrap(), "anna@example.com");
        assert_eq!(
            fs::read(store.auth_path()).unwrap(),
            chatgpt("anna", "w1", 5)
        );
        assert_eq!(names(&store).len(), 1);

        // Un altro account invece non deve toccare quello attivo.
        fs::write(&login, chatgpt("bruno", "w2", 1)).unwrap();
        store.import(&login).unwrap();
        assert_eq!(
            fs::read(store.auth_path()).unwrap(),
            chatgpt("anna", "w1", 5)
        );
        assert_eq!(names(&store).len(), 2);
    }

    #[test]
    fn older_root_never_overwrites_a_newer_copy() {
        let (_dir, store) = store();
        fs::write(store.account_path("anna"), chatgpt("anna", "w1", 9)).unwrap();
        fs::write(store.auth_path(), chatgpt("anna", "w1", 1)).unwrap();
        store.sync().unwrap();
        assert_eq!(
            fs::read(store.account_path("anna")).unwrap(),
            chatgpt("anna", "w1", 9)
        );
    }

    #[test]
    fn unusable_files_never_reach_the_root() {
        let (_dir, store) = store();
        let current = chatgpt("anna", "w1", 1);
        fs::write(store.auth_path(), &current).unwrap();
        fs::write(store.account_path("rotto"), "{").unwrap();
        fs::write(store.account_path("vuoto"), r#"{"OPENAI_API_KEY":null}"#).unwrap();
        for name in ["rotto", "vuoto", "inesistente"] {
            assert!(store.activate(name).is_err(), "{name}");
        }
        assert_eq!(fs::read(store.auth_path()).unwrap(), current);
        let list = store.list().unwrap();
        assert_eq!(list.iter().filter(|a| a.error.is_some()).count(), 2);

        // E un `auth.json` illeggibile non viene sovrascritto.
        fs::write(store.auth_path(), "{").unwrap();
        assert!(store.activate("anna@example.com").is_err());
        assert_eq!(fs::read(store.auth_path()).unwrap(), b"{");
    }

    #[test]
    fn api_keys_are_supported() {
        let (_dir, store) = store();
        fs::write(store.auth_path(), r#"{"OPENAI_API_KEY":"sk-test"}"#).unwrap();
        store.sync().unwrap();
        let list = store.list().unwrap();
        assert!(list[0].is_api_key && list[0].active);
        assert_eq!(list[0].name, "API key");
    }

    #[test]
    fn rename_and_delete() {
        let (_dir, store) = store();
        fs::write(store.account_path("a"), chatgpt("anna", "w1", 1)).unwrap();
        fs::write(store.account_path("b"), chatgpt("bruno", "w2", 1)).unwrap();

        assert!(store.rename("a", "B").is_err());
        assert!(store.rename("a", "  ").is_err());
        store.rename("a", "A").unwrap();
        store.rename("A", r"..\lavoro/casa").unwrap();
        assert!(store.account_path(".._lavoro_casa").exists());
        store.delete("b").unwrap();
        assert_eq!(names(&store).len(), 1);
    }

    #[test]
    fn waits_for_codex_to_release_the_lock() {
        let (_dir, store) = store();
        fs::write(store.account_path("anna"), chatgpt("anna", "w1", 1)).unwrap();
        let held = store.lock().unwrap();
        thread::scope(|s| {
            let switch = s.spawn(|| store.activate("anna"));
            thread::sleep(Duration::from_millis(150));
            assert!(!store.auth_path().exists());
            drop(held);
            switch.join().unwrap().unwrap();
        });
        assert!(store.auth_path().exists());
    }
}
