# Codex Account Switcher

**English** | [Italiano](README-it.md)

A desktop app written in Rust for using several accounts with [Codex CLI](https://github.com/openai/codex) and switching between them with one click, without signing in again each time.

![Account list](docs/screenshot.png)

Codex keeps one login at a time, in the `auth.json` file of the `.codex` folder. This app keeps a copy of each login in `.codex/accounts` and, when you pick an account, puts that copy in place of `auth.json`.

> Unofficial project, not affiliated with OpenAI.

## Features

- List of saved accounts, with email, plan and which one is active
- One-click account switching, for both the Codex app and the CLI
- Adds accounts through `codex login` without signing out the current one
- Automatically saves the account you are already signed in to
- Rename and delete
- Works with ChatGPT logins and API keys

## Requirements

- Windows 10 or 11. The code also covers macOS and Linux, but it has not been tested there.
- [Codex CLI](https://github.com/openai/codex) in your `PATH`, needed to add accounts and to switch account in the CLI
- [Rust](https://rustup.rs) 1.96 or later, needed only to build

## Installation

```sh
git clone https://github.com/Snow0xide/codex-account-switcher.git
cd codex-account-switcher
cargo build --release
```

The executable is `target/release/codex-account-switcher.exe`. It is a single file: you can move it anywhere and create a desktop shortcut to it.

## Usage

### First launch

If you are already signed in to Codex, that account appears in the list right away as **Active**.

### Adding an account

1. Press **Add account**: your browser opens on the sign-in page.
2. Sign in with the new account.
3. The account appears in the list. The active one does not change until you click the other.

If the browser signs in to the wrong account by itself, press **Copy link** and open the link in a private window.

You can also copy an `auth.json` you already have into `.codex/accounts` under any name you like, such as `work.json`. The **Open folder** button takes you there.

### Switching accounts

Click the account's row, then **restart Codex**. Sessions that are already open keep the previous account in memory and need to be closed: if one of them refreshes its tokens after the switch, the saved copy of that account may stop working.

Codex CLI sessions share a background server that stays running after you close them and remembers the old account. The app stops it for you, and the next `codex` starts it again with the new account. **Any work still running in the CLI is interrupted**, so let it finish before you switch.

### Renaming or deleting

Use the **Rename** and **Delete** buttons on the row. The name is only a label and matches the file name. To delete the active account, switch to another one first.

## Security

- The files in `.codex/accounts` contain **access tokens in plain text**, just like Codex's own `auth.json`. Anyone who gets them can use your accounts: do not share them or put them in a repository.
- The app does not connect to the internet. Signing in is handled by `codex login`.
- Do not use `codex logout` to switch accounts: it revokes the login, so the saved copy stops working too.

## How it works

```text
.codex/
├── auth.json          active account, read by Codex
├── auth.lock          lock shared with Codex
└── accounts/
    ├── jane@example.com.json
    └── work.json
```

**Switching.** Codex refreshes its tokens from time to time and rewrites `auth.json`, so a copy made only once sooner or later expires. That is why, on every switch, the app:

1. stops the CLI's background server, if there is one, with `codex app-server daemon stop`;
2. takes the lock on `auth.lock`, the same one Codex uses when it writes credentials;
3. updates the copy of the outgoing account with the current tokens;
4. checks that the chosen account's file is valid;
5. replaces `auth.json` atomically, with a temporary file and a rename.

If the server cannot be stopped, the app switches account anyway and warns you. If any other step fails, `auth.json` stays as it was.

**Recognising accounts.** Two files belong to the same account if they have the same user and the same ChatGPT workspace, even with different tokens. The same email in two workspaces counts as two accounts.

**Adding an account.** `codex login` runs with a temporary `CODEX_HOME` (`accounts/.login`), which is deleted when it finishes.

**Folder location.** The app uses the `CODEX_HOME` environment variable if it is set, otherwise `.codex` in your user folder.

## Troubleshooting

| Problem | Solution |
| --- | --- |
| Codex still uses the old account | Close every Codex session, including the app and the editor extension, and open them again |
| The app says Codex CLI may still use the previous account | Run `codex app-server daemon stop` in a terminal, then open `codex` again |
| `"codex" command not found` | Install Codex CLI, check that `codex --version` works and restart the app |
| The login does not finish | Press **Cancel** and try again: another open `codex login` may be using the sign-in port |
| An account asks you to sign in again | Its token has expired or been revoked: press **Add account** and sign in again, and the existing copy is updated |
| Switching has no effect | If `config.toml` contains `cli_auth_credentials_store = "keyring"` or `"auto"`, Codex may ignore `auth.json`: set it to `"file"` |

## Development

```sh
cargo test      # uses temporary folders, does not touch ~/.codex
cargo clippy --all-targets
cargo fmt
```

To try the app without touching your accounts, start it with a test `CODEX_HOME` (PowerShell):

```powershell
$env:CODEX_HOME = "$env:TEMP\codex-test"
cargo run --release
```

| File | Contents |
| --- | --- |
| `src/store.rs` | Account archive, switching, locking and their tests |
| `src/codex.rs` | Runs the `codex` command and stops its background server |
| `src/login.rs` | Signs in through `codex login` |
| `src/main.rs` | Interface, built with [egui](https://github.com/emilk/egui), and tests that simulate clicks |
| `src/theme.rs` | Colours, fonts and button style |
