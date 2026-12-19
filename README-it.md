# Codex Account Switcher

[English](README.md) | **Italiano**

App desktop in Rust per usare più account con [Codex CLI](https://github.com/openai/codex) e passare dall'uno all'altro con un clic, senza rifare ogni volta il login.

![Elenco degli account](docs/screenshot.png)

Codex conserva un solo login alla volta, nel file `auth.json` della cartella `.codex`. Questa app tiene una copia di ogni login in `.codex/accounts` e, quando scegli un account, la mette al posto di `auth.json`.

> Progetto non ufficiale, non affiliato a OpenAI. L'interfaccia dell'app è in inglese.

## Funzioni

- Elenco degli account salvati, con email, piano e indicazione di quello attivo
- Cambio di account con un clic, sia per l'app di Codex sia per la CLI
- Aggiunta di un account tramite `codex login`, senza scollegare quello in uso
- Salvataggio automatico dell'account con cui sei già collegato
- Rinomina ed eliminazione
- Supporto per login ChatGPT e API key

## Requisiti

- Windows 10 o 11. Il codice prevede anche macOS e Linux, ma lì non è stato provato.
- [Codex CLI](https://github.com/openai/codex) nel `PATH`, necessario per aggiungere account e per cambiare account nella CLI
- [Rust](https://rustup.rs) 1.96 o successivo, necessario solo per compilare

## Installazione

```sh
git clone https://github.com/Snow0xide/codex-account-switcher.git
cd codex-account-switcher
cargo build --release
```

L'eseguibile è `target/release/codex-account-switcher.exe`. È un file unico: puoi spostarlo dove vuoi e creare un collegamento sul desktop.

## Uso

### Primo avvio

Se sei già collegato a Codex, l'account compare subito nell'elenco come **Active** (attivo).

### Aggiungere un account

1. Premi **Add account**: si apre il browser con la pagina di accesso.
2. Accedi con il nuovo account.
3. L'account compare nell'elenco. Quello attivo non cambia finché non clicchi sull'altro.

Se il browser entra da solo con l'account sbagliato, premi **Copy link** e apri il link in una finestra anonima.

In alternativa, copia un `auth.json` che hai già in `.codex/accounts` con il nome che preferisci, per esempio `work.json`. Il pulsante **Open folder** ti porta lì.

### Cambiare account

Clicca sulla riga dell'account, poi **riavvia Codex**. Le sessioni già aperte tengono in memoria l'account precedente e vanno chiuse: se una di loro rinnova i token dopo il cambio, la copia salvata di quell'account può smettere di funzionare.

Le sessioni di Codex CLI condividono un server in background che resta acceso anche dopo averle chiuse e ricorda il vecchio account. L'app lo ferma al posto tuo e il prossimo `codex` lo riavvia con il nuovo account. **Il lavoro ancora in corso nella CLI viene interrotto**: lascialo finire prima di cambiare.

### Rinominare o eliminare

Usa i pulsanti **Rename** e **Delete** sulla riga. Il nome è solo un'etichetta e corrisponde al nome del file. Per eliminare l'account attivo devi prima passare a un altro.

## Sicurezza

- I file in `.codex/accounts` contengono **token di accesso in chiaro**, come l'`auth.json` di Codex. Chi li ottiene può usare i tuoi account: non condividerli e non metterli in un repository.
- L'app non si collega a internet. Il login è gestito da `codex login`.
- Non usare `codex logout` per cambiare account: revoca il login, quindi anche la copia salvata smette di funzionare.

## Come funziona

```text
.codex/
├── auth.json          account attivo, letto da Codex
├── auth.lock          lock condiviso con Codex
└── accounts/
    ├── jane@example.com.json
    └── work.json
```

**Cambio di account.** Codex rinnova periodicamente i token e riscrive `auth.json`, quindi una copia fatta una volta sola prima o poi scade. Per questo, a ogni cambio, l'app:

1. ferma il server in background della CLI, se c'è, con `codex app-server daemon stop`;
2. prende il lock su `auth.lock`, lo stesso che usa Codex quando scrive le credenziali;
3. aggiorna la copia dell'account uscente con i token attuali;
4. controlla che il file dell'account scelto sia valido;
5. sostituisce `auth.json` in modo atomico, con un file temporaneo e un rename.

Se il server non si ferma, l'app cambia comunque account e ti avvisa. Se fallisce un altro passaggio, `auth.json` resta com'era.

**Riconoscimento degli account.** Due file appartengono allo stesso account se hanno lo stesso utente e lo stesso workspace ChatGPT, anche con token diversi. La stessa email in due workspace conta come due account.

**Aggiunta di un account.** `codex login` viene eseguito con una `CODEX_HOME` temporanea (`accounts/.login`), eliminata al termine.

**Posizione della cartella.** L'app usa la variabile d'ambiente `CODEX_HOME`, se impostata, altrimenti `.codex` nella cartella utente.

## Problemi comuni

| Problema | Soluzione |
| --- | --- |
| Codex usa ancora il vecchio account | Chiudi tutte le sessioni di Codex, comprese l'app e l'estensione dell'editor, e riaprile |
| L'app avvisa che Codex CLI potrebbe usare ancora l'account precedente | Esegui `codex app-server daemon stop` in un terminale, poi riapri `codex` |
| `"codex" command not found` | Installa Codex CLI, controlla che `codex --version` funzioni e riavvia l'app |
| Il login non si completa | Premi **Cancel** e riprova: un altro `codex login` aperto può occupare la porta usata per l'accesso |
| Un account chiede di nuovo l'accesso | Il suo token è scaduto o è stato revocato: premi **Add account** e accedi di nuovo, la copia esistente viene aggiornata |
| I cambi non hanno effetto | Se in `config.toml` c'è `cli_auth_credentials_store = "keyring"` o `"auto"`, Codex può ignorare `auth.json`: imposta `"file"` |

## Sviluppo

```sh
cargo test      # usa cartelle temporanee, non tocca ~/.codex
cargo clippy --all-targets
cargo fmt
```

Per provare l'app senza toccare i tuoi account, avviala con una `CODEX_HOME` di prova (PowerShell):

```powershell
$env:CODEX_HOME = "$env:TEMP\codex-test"
cargo run --release
```

| File | Contenuto |
| --- | --- |
| `src/store.rs` | Archivio degli account, cambio, lock e relativi test |
| `src/codex.rs` | Esecuzione del comando `codex` e arresto del suo server in background |
| `src/login.rs` | Accesso tramite `codex login` |
| `src/main.rs` | Interfaccia grafica, con [egui](https://github.com/emilk/egui), e test che simulano i clic |
| `src/theme.rs` | Colori, font e stile dei pulsanti |
