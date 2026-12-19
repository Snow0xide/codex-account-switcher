//! Signs in to a new account through `codex login`.
//!
//! Runs with a temporary `CODEX_HOME`, so the active account is not touched.

use crate::codex;
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

pub struct Login {
    child: Child,
    home: PathBuf,
}

impl Login {
    /// `home` is recreated empty, and removed when the value is dropped.
    pub fn start(home: PathBuf) -> Result<Self, String> {
        let fail = |e: io::Error| format!("Could not prepare the login: {e}");
        if home.exists() {
            fs::remove_dir_all(&home).map_err(fail)?;
        }
        fs::create_dir_all(&home).map_err(fail)?;
        // We need the `auth.json` file, not the system keyring.
        fs::write(
            home.join("config.toml"),
            "cli_auth_credentials_store = \"file\"\n",
        )
        .map_err(fail)?;

        match spawn(&home) {
            Ok(child) => Ok(Self { child, home }),
            Err(e) => {
                let _ = fs::remove_dir_all(&home);
                Err(e)
            }
        }
    }

    /// `None` while the login is running, then the path of the new `auth.json`.
    pub fn poll(&mut self) -> Option<Result<PathBuf, String>> {
        let status = match self.child.try_wait() {
            Ok(None) => return None,
            Ok(Some(status)) => status,
            Err(e) => return Some(Err(format!("Login interrupted: {e}"))),
        };
        let auth = self.home.join("auth.json");
        Some(if status.success() && auth.exists() {
            Ok(auth)
        } else {
            Err(format!("Login failed: {}", codex::reason(&self.output())))
        })
    }

    /// Link to open by hand, for example in a private window.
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
            // With the npm install `codex` is a script: its child must be closed too.
            #[cfg(windows)]
            let _ = codex::quiet(Command::new("taskkill").args([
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

fn spawn(home: &Path) -> Result<Child, String> {
    codex::run(home, &["login"], |command| {
        let log = File::create(home.join("login.log"))?;
        command.stdout(log.try_clone()?).stderr(log).spawn()
    })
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
