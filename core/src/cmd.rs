//! Subprocess helpers.
//!
//! Every backend works by shelling out to a package manager, so this is the single
//! choke point for that. Keeping it in one place means argument handling, timeouts and
//! the "is this binary even here" check are consistent, and it gives the test suite one
//! seam to record fixtures against.

use anyhow::{anyhow, Result};
use std::ffi::OsStr;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

/// Result of a completed command. We keep stderr even on success, because several
/// package managers write useful notes there while exiting zero.
#[derive(Debug, Clone)]
pub struct Run {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Run {
    pub fn ok(&self) -> bool {
        self.status == 0
    }

    /// stdout if the command succeeded, otherwise an error carrying stderr, which is
    /// what the user needs to see when something goes wrong.
    pub fn stdout_or_err(&self, what: &str) -> Result<&str> {
        if self.ok() {
            Ok(&self.stdout)
        } else {
            Err(anyhow!(
                "{what} exited {}: {}",
                self.status,
                first_meaningful_line(&self.stderr).unwrap_or("no error output")
            ))
        }
    }

    /// stdout lines, blanks dropped. The shape almost every parser wants.
    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.stdout
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.is_empty())
    }
}

/// The first line of stderr with actual content, for one-line error messages.
fn first_meaningful_line(s: &str) -> Option<&str> {
    s.lines().map(str::trim).find(|l| !l.is_empty())
}

/// Run a command to completion and capture its output.
///
/// Never inherits stdin: a package manager that decides to ask an interactive question
/// would otherwise hang the whole app with no visible prompt. It sees a closed stdin,
/// gives up, and we surface the failure.
pub fn run<S: AsRef<OsStr>>(program: &str, args: &[S]) -> Result<Run> {
    run_with_env(program, args, &[])
}

/// As [`run`], with extra environment variables.
///
/// Used for the non-interactive and locale settings that keep package-manager output
/// stable and parseable: `LC_ALL=C` in particular, without which every parser here
/// would break on a non-English system.
pub fn run_with_env<S: AsRef<OsStr>>(
    program: &str,
    args: &[S],
    env: &[(&str, &str)],
) -> Result<Run> {
    let mut c = Command::new("/usr/bin/timeout");
    c.args([
        "-k",
        "2",
        if program == "snap" { "5" } else { "18" },
        program,
    ]);
    c.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .env("COREPACK_ENABLE_NETWORK", "0")
        .env("DEBIAN_FRONTEND", "noninteractive");
    for (k, v) in env {
        c.env(k, v);
    }
    let out: Output = c
        .output()
        .map_err(|e| anyhow!("could not run `{program}`: {e}"))?;
    Ok(Run {
        status: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

/// Whether an executable exists on PATH. Cheap enough to call during the startup probe.
pub fn have(program: &str) -> bool {
    which::which(program).is_ok()
}

/// Absolute path to an executable, for building the argv we show the user.
pub fn path_of(program: &str) -> Option<String> {
    which::which(program)
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

/// Placeholder so the timeout dependency stays wired while backends land.
#[allow(dead_code)]
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
