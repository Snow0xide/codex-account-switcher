//! Runs the `codex` command.

use std::{
    io,
    path::Path,
    process::{Command, Stdio},
};

/// The official installer provides an .exe, npm a .cmd script.
const PROGRAMS: &[&str] = if cfg!(windows) {
    &["codex.exe", "codex.cmd"]
} else {
    &["codex"]
};

/// Prepares `codex <args>` on the given `CODEX_HOME` and starts it with `run`.
pub fn run<T>(
    home: &Path,
    args: &[&str],
    mut run: impl FnMut(&mut Command) -> io::Result<T>,
) -> Result<T, String> {
    for program in PROGRAMS {
        let mut command = Command::new(program);
        command
            .args(args)
            .env("CODEX_HOME", home)
            .stdin(Stdio::null());
        match run(quiet(&mut command)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Could not start \"codex {}\": {e}", args.join(" "))),
            Ok(value) => return Ok(value),
        }
    }
    Err("\"codex\" command not found: install Codex CLI or add it to PATH".to_owned())
}

/// Stops the background server shared by the CLI sessions, if there is one.
///
/// It outlives the sessions and keeps the credentials in memory, so a new
/// `auth.json` is ignored until it restarts. The next `codex` starts it again.
pub fn stop_daemon(home: &Path) -> Result<(), String> {
    // Codex creates this folder the first time it starts the server. Versions
    // without the server do not have it, and would not know the command either.
    if !home.join("app-server-daemon").exists() {
        return Ok(());
    }
    // Succeeds even if the server is not running.
    let output = run(home, &["app-server", "daemon", "stop"], Command::output)?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "Could not stop the Codex background server: {}",
        reason(&String::from_utf8_lossy(&output.stderr))
    ))
}

/// The last line printed by Codex, which is the cause of the error.
pub fn reason(output: &str) -> &str {
    let line = output.lines().rev().find(|l| !l.trim().is_empty());
    line.unwrap_or("no details from Codex").trim()
}

/// Keeps an app without a console from opening one for the child process.
pub fn quiet(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_daemon_there_is_nothing_to_stop() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(stop_daemon(home.path()), Ok(()));
    }

    #[test]
    fn reason_is_the_last_line() {
        assert_eq!(reason("Error: x\n\nCaused by:\n    denied\n\n"), "denied");
        assert_eq!(reason(" \n"), "no details from Codex");
    }
}
