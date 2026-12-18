//! Login di un nuovo account tramite `codex login`.
//!
//! Gira con una `CODEX_HOME` temporanea, così l'account attivo non viene toccato.

use std::{
    fs::{self, File},
    io,
    path::PathBuf,
    process::{Child, Command, Stdio},
};

pub struct Login {
    child: Child,
    home: PathBuf,
}

impl Login {
    /// `home` viene ricreata vuota e rimossa quando il valore è distrutto.
    pub fn start(home: PathBuf) -> Result<Self, String> {
        let fail = |e: io::Error| format!("Impossibile preparare il login: {e}");
        if home.exists() {
            fs::remove_dir_all(&home).map_err(fail)?;
        }
        fs::create_dir_all(&home).map_err(fail)?;
        // Serve il file `auth.json`, non il portachiavi del sistema.
        fs::write(
            home.join("config.toml"),
            "cli_auth_credentials_store = \"file\"\n",
        )
        .map_err(fail)?;

        match spawn(&home) {
            Ok(child) => Ok(Self { child, home }),
            Err(e) => {
                let _ = fs::remove_dir_all(&home);
                Err(match e.kind() {
                    io::ErrorKind::NotFound => {
                        "Comando \"codex\" non trovato: installa Codex CLI o aggiungilo al PATH"
                            .to_owned()
                    }
                    _ => format!("Avvio di \"codex login\" fallito: {e}"),
                })
            }
        }
    }

    /// `None` finché il login è in corso, poi il percorso del nuovo `auth.json`.
    pub fn poll(&mut self) -> Option<Result<PathBuf, String>> {
        let status = match self.child.try_wait() {
            Ok(None) => return None,
            Ok(Some(status)) => status,
            Err(e) => return Some(Err(format!("Login interrotto: {e}"))),
        };
        let auth = self.home.join("auth.json");
        Some(if status.success() && auth.exists() {
            Ok(auth)
        } else {
            let output = self.output();
            let reason = output.lines().rev().find(|l| !l.trim().is_empty());
            Err(format!(
                "Login non riuscito: {}",
                reason.unwrap_or("nessun dettaglio da Codex").trim()
            ))
        })
    }

    /// Link da aprire a mano, ad esempio in una finestra anonima.
    pub fn url(&self) -> Option<String> {
        find_url(&self.output())
    }

    fn output(&self) -> String {
        let bytes = fs::read(self.home.join("login.log")).unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            // Con l'installazione npm `codex` è uno script: va chiuso anche il figlio.
            #[cfg(windows)]
            let _ = quiet(Command::new("taskkill").args([
                "/T",
                "/F",
                "/PID",
                &self.child.id().to_string(),
            ]))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        let _ = fs::remove_dir_all(&self.home);
    }
}

fn spawn(home: &PathBuf) -> io::Result<Child> {
    // L'installer ufficiale fornisce un .exe, npm uno script .cmd.
    let programs: &[&str] = if cfg!(windows) {
        &["codex.exe", "codex.cmd"]
    } else {
        &["codex"]
    };
    let mut result = Err(io::ErrorKind::NotFound.into());
    for program in programs {
        let log = File::create(home.join("login.log"))?;
        result = quiet(Command::new(program).arg("login").env("CODEX_HOME", home))
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn();
        if !matches!(&result, Err(e) if e.kind() == io::ErrorKind::NotFound) {
            break;
        }
    }
    result
}

/// Evita che un'app senza console ne faccia comparire una per il processo figlio.
fn quiet(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
    }
    command
}

fn find_url(output: &str) -> Option<String> {
    output
        .split_whitespace()
        .find(|word| word.starts_with("https://") && word.contains("/oauth/authorize"))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_login_link() {
        let output = "Starting local login server on http://localhost:1455.\n\
            If your browser did not open, navigate to this URL:\n\n\
            https://auth.openai.com/oauth/authorize?state=x\n";
        assert_eq!(
            find_url(output).as_deref(),
            Some("https://auth.openai.com/oauth/authorize?state=x")
        );
        assert_eq!(find_url("http://localhost:1455"), None);
    }
}
