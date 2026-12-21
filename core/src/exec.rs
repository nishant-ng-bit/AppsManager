//! Running an approved plan.
//!
//! The one place in the codebase that changes the system. Two rules hold it together:
//!
//! 1. **Only a plan can be executed.** This module takes an [`ActionPlan`] that a backend
//!    produced and the gate approved. It never accepts a command from a caller, which is what
//!    keeps the IPC surface from being a way to run arbitrary privileged commands.
//! 2. **The gate is re-checked here.** Even though `plan_action` already applied it, a blocked
//!    plan is refused again at the point of execution. Defence in depth costs one comparison
//!    and removes any possibility of a future code path that forgets.

use anyhow::{anyhow, Result};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

use crate::model::{ActionPlan, OutputLine, OutputStream};
use crate::safety::gate;

/// How privilege is obtained for actions that need root.
///
/// `pkexec` is used rather than `sudo` because it prompts through the desktop's own polkit
/// agent — the same dialog the user sees for any other administrative action — instead of
/// needing a terminal. It also refuses to run without a proper authentication agent, which is
/// the correct failure mode: better to report that than to hang waiting on a password prompt
/// nobody can see.
const PRIVILEGE_HELPER: &str = "/usr/bin/pkexec";

/// Outcome of a completed run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub exit_code: i32,
    pub succeeded: bool,
}

/// Whether this process is already root, in which case no escalation is needed.
fn is_root() -> bool {
    // SAFETY: `geteuid` has no preconditions and cannot fail.
    unsafe { libc_geteuid() == 0 }
}

// Avoiding a dependency on the whole `libc` crate for one call.
extern "C" {
    #[link_name = "geteuid"]
    fn libc_geteuid() -> u32;
}

/// Build the argv actually handed to the operating system.
///
/// The program name is resolved to an absolute path before `pkexec` sees it: pkexec clears the
/// environment, so a bare `apt-get` would be looked up against a `PATH` the caller does not
/// control, and being explicit about which binary runs as root is worth the extra lookup.
pub fn resolve_command(plan: &ActionPlan) -> Result<Vec<String>> {
    let (program, args) = plan
        .command
        .split_first()
        .ok_or_else(|| anyhow!("this plan has no command to run"))?;

    let absolute = if plan.requires_root {
        crate::cmd::path_of(&format!("/usr/bin/{program}"))
    } else {
        crate::cmd::path_of(program)
    }
    .ok_or_else(|| anyhow!("`{program}` is not installed on this system"))?;

    let mut argv = Vec::new();
    if plan.requires_root && !is_root() {
        let helper = crate::cmd::path_of(PRIVILEGE_HELPER).ok_or_else(|| {
            anyhow!(
                "This action needs administrator rights, but `{PRIVILEGE_HELPER}` is not \
                 installed, so there is no way to ask for them."
            )
        })?;
        argv.push(helper);
    }
    argv.push(absolute);
    argv.extend(args.iter().cloned());
    Ok(argv)
}

/// Run an approved plan, reporting each line of output as it arrives.
///
/// `on_line` is called from the reading threads, so a caller forwarding to a UI should treat it
/// as potentially concurrent. Output is streamed rather than collected because a package
/// manager can spend a minute unpacking, and a progress-free wait is indistinguishable from a
/// hang.
pub fn run_plan<F>(plan: &ActionPlan, mut on_line: F) -> Result<Outcome>
where
    F: FnMut(OutputLine) + Send + 'static,
{
    // Rule 2: refuse a blocked plan even though `plan_action` already applied the gate.
    if plan.is_blocked() {
        return Err(anyhow!(
            "{}",
            plan.blocked_reason
                .as_deref()
                .unwrap_or("This action was blocked by the safety gate.")
        ));
    }
    if !gate::is_executable(plan) {
        return Err(anyhow!("This action was blocked by the safety gate."));
    }

    let argv = resolve_command(plan)?;
    let (program, args) = argv
        .split_first()
        .expect("resolve_command returns a program");

    on_line(OutputLine {
        stream: OutputStream::Meta,
        text: format!("$ {}", argv.join(" ")),
    });

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("LC_ALL", "C")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .spawn()
        .map_err(|e| anyhow!("could not start `{program}`: {e}"))?;

    let (tx, rx) = std::sync::mpsc::channel::<OutputLine>();

    // One thread per pipe. Reading them sequentially would deadlock as soon as the process
    // filled the pipe we were not reading.
    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        readers.push(spawn_reader(stdout, OutputStream::Stdout, tx.clone()));
    }
    if let Some(stderr) = child.stderr.take() {
        readers.push(spawn_reader(stderr, OutputStream::Stderr, tx.clone()));
    }
    drop(tx);

    for line in rx {
        on_line(line);
    }
    for reader in readers {
        let _ = reader.join();
    }

    let status = child
        .wait()
        .map_err(|e| anyhow!("`{program}` failed: {e}"))?;
    let exit_code = status.code().unwrap_or(-1);

    on_line(OutputLine {
        stream: OutputStream::Meta,
        text: describe_exit(exit_code, plan.requires_root && !is_root()),
    });

    Ok(Outcome {
        exit_code,
        succeeded: status.success(),
    })
}

fn spawn_reader<R: std::io::Read + Send + 'static>(
    pipe: R,
    stream: OutputStream,
    tx: std::sync::mpsc::Sender<OutputLine>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
            if tx.send(OutputLine { stream, text: line }).is_err() {
                break;
            }
        }
    })
}

/// Turn an exit code into something a person can act on.
///
/// pkexec's own failure codes are worth translating: 126 and 127 mean the authentication
/// dialog was dismissed or could not be shown, which is a completely different situation from
/// the package manager itself failing, and reporting it as "exited 126" tells the user nothing.
fn describe_exit(code: i32, escalated: bool) -> String {
    match code {
        0 => "Finished successfully.".into(),
        126 if escalated => {
            "Cancelled — the administrator password prompt was dismissed. Nothing was changed."
                .into()
        }
        127 if escalated => "Could not ask for administrator rights: no authentication agent \
                             is running. Nothing was changed."
            .into(),
        other => format!("Failed: the command exited with status {other}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Action, BackendId};

    fn plan(command: &[&str], requires_root: bool) -> ActionPlan {
        ActionPlan {
            action: Action::Remove,
            backend: BackendId::Apt,
            target: "example".into(),
            will_remove: vec!["example".into()],
            will_install: vec![],
            will_upgrade: vec![],
            disk_delta_bytes: None,
            download_bytes: None,
            protected_casualties: vec![],
            blocked_reason: None,
            command: command.iter().map(|s| s.to_string()).collect(),
            requires_root,
            raw_output: String::new(),
        }
    }

    #[test]
    fn a_blocked_plan_is_refused_at_execution_time() {
        // The gate already ran in `plan_action`; this is the second, independent check, so that
        // no future code path can reach execution with a blocked plan.
        let mut p = plan(&["true"], false);
        p.blocked_reason = Some("would remove the kernel".into());
        p.protected_casualties = vec!["linux-image-generic".into()];

        let err = run_plan(&p, |_| {}).unwrap_err().to_string();
        assert!(err.contains("would remove the kernel"), "{err}");
    }

    #[test]
    fn an_unprivileged_command_runs_directly() {
        let argv = resolve_command(&plan(&["true"], false)).unwrap();
        assert_eq!(argv.len(), 1);
        // Resolved to an absolute path rather than left as a bare name.
        assert!(argv[0].ends_with("/true"), "{argv:?}");
    }

    #[test]
    fn a_privileged_command_is_wrapped_in_the_polkit_helper() {
        let argv = resolve_command(&plan(&["true", "--flag"], true)).unwrap();
        // Only meaningful when the test is not itself running as root.
        if !is_root() {
            assert!(argv[0].ends_with("/pkexec"), "{argv:?}");
            assert!(argv[1].ends_with("/true"), "{argv:?}");
        }
        assert_eq!(argv.last().unwrap(), "--flag");
    }

    #[test]
    fn a_missing_program_is_reported_before_anything_runs() {
        let err = resolve_command(&plan(&["definitely-not-a-real-binary-xyz"], false))
            .unwrap_err()
            .to_string();
        assert!(err.contains("not installed"), "{err}");
    }

    #[test]
    fn an_empty_command_is_refused() {
        let err = resolve_command(&plan(&[], false)).unwrap_err().to_string();
        assert!(err.contains("no command"), "{err}");
    }

    #[test]
    fn output_is_streamed_and_the_exit_status_reported() {
        use std::sync::{Arc, Mutex};

        let lines = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&lines);

        let outcome = run_plan(&plan(&["echo", "hello"], false), move |l| {
            sink.lock().unwrap().push(l);
        })
        .unwrap();

        assert!(outcome.succeeded);
        assert_eq!(outcome.exit_code, 0);

        let captured = lines.lock().unwrap();
        // The command itself is echoed first, so the log shows exactly what ran.
        assert_eq!(captured[0].stream, OutputStream::Meta);
        assert!(captured[0].text.starts_with("$ "));
        assert!(captured.iter().any(|l| l.text == "hello"));
        assert!(captured.last().unwrap().text.contains("successfully"));
    }

    #[test]
    fn a_failing_command_reports_its_status_without_erroring() {
        // A package manager refusing to do something is a result, not an exception — the user
        // needs to see its output either way.
        let outcome = run_plan(&plan(&["false"], false), |_| {}).unwrap();
        assert!(!outcome.succeeded);
        assert_ne!(outcome.exit_code, 0);
    }

    #[test]
    fn a_dismissed_password_prompt_is_explained_rather_than_shown_as_a_code() {
        assert!(describe_exit(126, true).contains("dismissed"));
        assert!(describe_exit(127, true).contains("authentication agent"));
        // The same codes from the command itself are not misattributed to polkit.
        assert!(describe_exit(126, false).contains("status 126"));
        assert!(describe_exit(0, true).contains("successfully"));
    }
}
