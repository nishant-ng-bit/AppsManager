//! Docker and Podman backend.
//!
//! The reason this file exists in the shape it does: on this development machine the Docker
//! CLI is installed and the daemon is not running. The previous version of this project
//! rendered an empty Containers list in that situation, with no explanation and no way
//! forward, and an empty list is indistinguishable from "you have no containers". Being
//! installed and being usable are different states, and [`BackendHealth`] exists to say which
//! one you are in.

use anyhow::{Context, Result};

use crate::cmd;
use crate::model::*;

/// Both engines take the same arguments for everything used here, so one implementation
/// serves both and the only difference is which binary gets called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Docker,
    Podman,
}

impl Engine {
    fn binary(self) -> &'static str {
        match self {
            Self::Docker => "docker",
            Self::Podman => "podman",
        }
    }

    fn backend_id(self) -> BackendId {
        match self {
            Self::Docker => BackendId::Docker,
            Self::Podman => BackendId::Podman,
        }
    }

    /// The systemd unit to offer starting when the daemon is down.
    ///
    /// Podman is socket-activated and normally needs nothing started, so only Docker gets an
    /// offer — suggesting a unit that does not need starting would be worse than staying quiet.
    fn fix_unit(self) -> Option<&'static str> {
        match self {
            Self::Docker => Some("docker.service"),
            Self::Podman => None,
        }
    }
}

pub struct Containers {
    engine: Engine,
    available: bool,
}

impl Containers {
    pub fn new(engine: Engine) -> Self {
        Self {
            available: cmd::have(engine.binary()),
            engine,
        }
    }
}

/// One container, from `docker ps -a --format '{{json .}}'`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    /// `running`, `exited`, `created`, `paused`, `restarting`, `dead`.
    pub state: String,
    /// The human summary, e.g. `Exited (0) 3 weeks ago`.
    pub status: String,
    pub ports: String,
    /// Restart policy: `no`, `always`, `unless-stopped`, `on-failure`. This is the container's
    /// equivalent of "starts automatically", which is why it is fetched at all.
    pub restart_policy: String,
}

impl Container {
    pub fn is_running(&self) -> bool {
        matches!(self.state.as_str(), "running" | "restarting")
    }

    /// Whether the container comes back on its own after a reboot or a crash.
    ///
    /// `None` when we could not read the policy, which is distinct from having read it and
    /// found `no` — the interface shows "unknown" rather than asserting it will not restart.
    pub fn restarts_automatically(&self) -> Option<bool> {
        match self.restart_policy.as_str() {
            "" => None,
            "no" | "none" => Some(false),
            _ => Some(true),
        }
    }
}

/// Parse the newline-delimited JSON that both engines emit for `--format '{{json .}}'`.
///
/// Field names differ subtly between Docker and Podman — Docker gives `Names` as a string,
/// Podman gives `Names` as an array — so each field is read defensively and a malformed line is
/// skipped rather than failing the whole listing.
pub fn parse_ps(output: &str) -> Vec<Container> {
    output
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|line| {
            let v: serde_json::Value = serde_json::from_str(line).ok()?;
            let id = string_field(&v, &["ID", "Id"])?;
            Some(Container {
                name: string_field(&v, &["Names", "Name"]).unwrap_or_else(|| id.clone()),
                image: string_field(&v, &["Image"]).unwrap_or_default(),
                state: string_field(&v, &["State"])
                    .unwrap_or_default()
                    .to_lowercase(),
                status: string_field(&v, &["Status"]).unwrap_or_default(),
                ports: string_field(&v, &["Ports"]).unwrap_or_default(),
                restart_policy: String::new(),
                id,
            })
        })
        .collect()
}

/// Read the first present key, accepting either a string or the first element of an array.
fn string_field(v: &serde_json::Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        match v.get(key) {
            Some(serde_json::Value::String(s)) if !s.is_empty() => return Some(s.clone()),
            // Podman reports Names as ["my-container"].
            Some(serde_json::Value::Array(a)) => {
                if let Some(serde_json::Value::String(s)) = a.first() {
                    if !s.is_empty() {
                        return Some(s.clone());
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// A dangling image: one with no tag and no container using it.
///
/// Left behind by every rebuild, and on a developer's machine they are usually the largest
/// single block of reclaimable space after old package revisions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DanglingImage {
    pub id: String,
    pub size_bytes: Option<u64>,
}

/// Parse `docker images --filter dangling=true --format '{{json .}}'`.
///
/// The `Size` field is human-formatted (`1.42GB`), because neither engine offers a byte count
/// in this output.
pub fn parse_dangling_images(output: &str) -> Vec<DanglingImage> {
    output
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|line| {
            let v: serde_json::Value = serde_json::from_str(line).ok()?;
            Some(DanglingImage {
                id: string_field(&v, &["ID", "Id"])?,
                size_bytes: string_field(&v, &["Size"]).and_then(|s| parse_image_size(&s)),
            })
        })
        .collect()
}

/// Parse a container engine's human-formatted size, e.g. `1.42GB`, `356MB`, `12kB`.
///
/// Binary units, unlike snapd's decimal ones — both engines compute these as powers of 1024
/// while printing the SI-looking suffix.
fn parse_image_size(s: &str) -> Option<u64> {
    let s = s.trim();
    let split = s.find(|c: char| c.is_alphabetic())?;
    let (number, unit) = s.split_at(split);
    let value: f64 = number.trim().parse().ok()?;
    let multiplier = match unit.trim().to_ascii_uppercase().as_str() {
        "B" => 1_f64,
        "KB" | "KIB" => 1024.0,
        "MB" | "MIB" => 1024f64.powi(2),
        "GB" | "GIB" => 1024f64.powi(3),
        "TB" | "TIB" => 1024f64.powi(4),
        _ => return None,
    };
    Some((value * multiplier) as u64)
}

/// Classify a container by what stopping or removing it costs.
///
/// There is no dependency graph to consult and no metadata saying how important a container is,
/// so the only honest tiering is by state: a stopped container holds nothing running, a running
/// one might be doing something the user needs. Nothing here is ever `Protected` — a container
/// is not part of the operating system, and blocking its removal would be paternalistic.
fn classify(c: &Container) -> Safety {
    if c.is_running() {
        return Safety::new(
            SafetyTier::Risky,
            "Running",
            "This container is running. Stopping it interrupts whatever it is serving, and \
             removing it discards anything written outside a mounted volume.",
        );
    }

    Safety::new(
        SafetyTier::Risky,
        "Stopped",
        "Stopped, so nothing depends on it right now — but removing it discards any data \
         written inside the container rather than to a volume.",
    )
}

/// Read the restart policy for every container in one call, keyed by container id.
///
/// `inspect` accepts every id at once, so this costs one process rather than one per container.
fn read_restart_policies(
    engine: Engine,
    ids: &[String],
) -> std::collections::HashMap<String, String> {
    if ids.is_empty() {
        return Default::default();
    }
    let mut args = vec![
        "inspect".to_string(),
        "--format".to_string(),
        "{{.Id}} {{.HostConfig.RestartPolicy.Name}}".to_string(),
    ];
    args.extend(ids.iter().cloned());

    let Ok(run) = cmd::run(engine.binary(), &args) else {
        return Default::default();
    };
    run.lines()
        .filter_map(|l| {
            let (id, policy) = l.split_once(' ')?;
            // `ps` reports a short id and `inspect` a long one; index by the short form so the
            // lookup matches.
            let short: String = id.chars().take(12).collect();
            Some((short, policy.trim().to_string()))
        })
        .collect()
}

/// Classify the daemon's failure mode from what the CLI said.
///
/// Matched on message content rather than exit status because both engines exit 1 for every
/// kind of failure, and the difference between "start the daemon" and "add yourself to the
/// docker group" is the whole value of reporting it.
fn health_from_error(engine: Engine, stderr: &str) -> BackendHealth {
    let lower = stderr.to_lowercase();

    if lower.contains("permission denied") || lower.contains("connect: permission denied") {
        return BackendHealth::NeedsPermission {
            detail: format!(
                "{} is running but your user cannot talk to it. Adding yourself to the \
                 `{}` group and logging back in usually fixes this.",
                engine.binary(),
                engine.binary()
            ),
        };
    }

    // Docker 27+ says "failed to connect to the docker API"; older versions and Podman say
    // "cannot connect to the Docker daemon". A missing socket file produces the same class of
    // failure and is the case on a machine where the service simply is not started.
    let daemon_down = lower.contains("cannot connect")
        || lower.contains("failed to connect")
        || lower.contains("no such file or directory")
        || lower.contains("is the docker daemon running");

    if daemon_down {
        return BackendHealth::DaemonStopped {
            detail: format!(
                "{} is installed but its daemon is not running, so containers cannot be \
                 listed or started.",
                engine.binary()
            ),
            fix_unit: engine.fix_unit().map(str::to_string),
        };
    }

    BackendHealth::Error {
        detail: stderr
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("the container engine returned an error")
            .to_string(),
    }
}

impl Containers {
    /// Untagged images no container references. Reported as items so they appear alongside
    /// everything else reclaimable rather than in a separate mechanism.
    fn dangling_images(&self) -> Vec<Item> {
        let Ok(run) = cmd::run(
            self.engine.binary(),
            &[
                "images",
                "--filter",
                "dangling=true",
                "--format",
                "{{json .}}",
            ],
        ) else {
            return Vec::new();
        };
        if !run.ok() {
            return Vec::new();
        }

        parse_dangling_images(&run.stdout)
            .into_iter()
            .map(|img| {
                let short: String = img.id.chars().take(12).collect();
                Item {
                    id: format!("{}:image:{}", self.engine.binary(), img.id),
                    backend: self.engine.backend_id(),
                    name: short.clone(),
                    display_name: Some(format!("Untagged image {short}")),
                    version: None,
                    summary: Some(
                        "An intermediate image left behind by a build, with no tag and no \
                         container using it."
                            .into(),
                    ),
                    size_bytes: img.size_bytes,
                    install_reason: InstallReason::Auto,
                    safety: Safety::new(
                        SafetyTier::Safe,
                        "Dangling image",
                        "Untagged and unreferenced. Nothing can start from it, so removing it \
                         only frees disk space.",
                    ),
                    // An image is not something that runs; the container started from it is.
                    toggle: ToggleKind::None,
                    is_running: None,
                    is_enabled: None,
                    usage: Usage::default(),
                    depends_on: Vec::new(),
                    required_by: Vec::new(),
                    is_application: false,
                    icon: None,
                    category: None,
                }
            })
            .collect()
    }
}

/// The user-facing sentence out of a health verdict.
fn health_detail(health: &BackendHealth) -> String {
    match health {
        BackendHealth::DaemonStopped { detail, .. }
        | BackendHealth::NeedsPermission { detail }
        | BackendHealth::Error { detail } => detail.clone(),
        BackendHealth::Ready => "ready".into(),
        BackendHealth::Absent => "not installed".into(),
    }
}

/// Pull the container or image id back out of `docker:container:<id>`.
fn container_id(item_id: &str) -> Option<&str> {
    let (_, rest) = item_id.split_once(':')?;
    let (kind, id) = rest.split_once(':')?;
    (kind == "container").then_some(id)
}

/// As [`container_id`], for `docker:image:<id>`.
fn image_id(item_id: &str) -> Option<&str> {
    let (_, rest) = item_id.split_once(':')?;
    let (kind, id) = rest.split_once(':')?;
    (kind == "image").then_some(id)
}

impl Containers {
    /// Removing a dangling image. The only action an image supports.
    fn image_plan(&self, action: Action, item: &Item, image: &str) -> Result<ActionPlan> {
        if !action.is_destructive() {
            anyhow::bail!(
                "An image does not run — it is the template a container is created from. \
                 Start or stop the container instead."
            );
        }

        Ok(ActionPlan {
            action,
            backend: self.engine.backend_id(),
            target: item.name.clone(),
            will_remove: vec![item.name.clone()],
            will_install: Vec::new(),
            will_upgrade: Vec::new(),
            disk_delta_bytes: item.size_bytes.map(|b| -(b as i64)),
            download_bytes: None,
            protected_casualties: Vec::new(),
            blocked_reason: None,
            command: vec![
                self.engine.binary().to_string(),
                "rmi".to_string(),
                image.to_string(),
            ],
            requires_root: false,
            raw_output: format!(
                "Untagged and unreferenced, so `{} rmi` cannot affect a running container.",
                self.engine.binary()
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verbatim stderr from `docker ps -a` on this machine, where the CLI is installed and the
    /// daemon is not running. This exact case is what the health model exists for.
    const DOCKER_DAEMON_DOWN: &str = "failed to connect to the docker API at \
unix:///var/run/docker.sock; check if the path is correct and if the daemon is running: \
dial unix /var/run/docker.sock: connect: no such file or directory";

    #[test]
    fn a_stopped_docker_daemon_is_reported_with_a_unit_to_start() {
        let health = health_from_error(Engine::Docker, DOCKER_DAEMON_DOWN);
        match health {
            BackendHealth::DaemonStopped { detail, fix_unit } => {
                assert_eq!(fix_unit.as_deref(), Some("docker.service"));
                assert!(detail.contains("daemon is not running"), "{detail}");
            }
            other => panic!("expected DaemonStopped, got {other:?}"),
        }
    }

    #[test]
    fn the_older_docker_wording_is_recognised_too() {
        let health = health_from_error(
            Engine::Docker,
            "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. \
             Is the docker daemon running?",
        );
        assert!(matches!(health, BackendHealth::DaemonStopped { .. }));
    }

    #[test]
    fn a_group_membership_problem_is_not_confused_with_a_stopped_daemon() {
        // These need completely different advice, which is the whole reason for matching on the
        // message rather than the exit status.
        let health = health_from_error(
            Engine::Docker,
            "permission denied while trying to connect to the Docker daemon socket",
        );
        match health {
            BackendHealth::NeedsPermission { detail } => {
                assert!(detail.contains("group"), "{detail}");
            }
            other => panic!("expected NeedsPermission, got {other:?}"),
        }
    }

    #[test]
    fn podman_is_not_offered_a_unit_to_start() {
        // Podman is socket-activated; suggesting a service to start would send the user after
        // something that does not need starting.
        let health = health_from_error(Engine::Podman, "Cannot connect to Podman");
        match health {
            BackendHealth::DaemonStopped { fix_unit, .. } => assert_eq!(fix_unit, None),
            other => panic!("expected DaemonStopped, got {other:?}"),
        }
    }

    #[test]
    fn an_unrecognised_failure_stays_a_plain_error() {
        let health = health_from_error(Engine::Docker, "\n\nsomething else went wrong\n");
        match health {
            BackendHealth::Error { detail } => assert_eq!(detail, "something else went wrong"),
            other => panic!("expected Error, got {other:?}"),
        }
    }

    #[test]
    fn parses_docker_ps_json() {
        let out = concat!(
            r#"{"ID":"9f2a1b3c4d5e","Names":"web","Image":"nginx:latest","State":"running","Status":"Up 3 hours","Ports":"0.0.0.0:8080->80/tcp"}"#,
            "\n",
            r#"{"ID":"aa11bb22cc33","Names":"db","Image":"postgres:16","State":"exited","Status":"Exited (0) 3 weeks ago","Ports":""}"#,
            "\n",
        );
        let cs = parse_ps(out);
        assert_eq!(cs.len(), 2);
        assert_eq!(cs[0].name, "web");
        assert!(cs[0].is_running());
        assert_eq!(cs[1].name, "db");
        assert!(!cs[1].is_running());
    }

    #[test]
    fn parses_podmans_array_shaped_names() {
        // Podman reports Names as an array where Docker reports a string.
        let out = r#"{"Id":"deadbeef1234","Names":["tools"],"Image":"alpine","State":"exited","Status":"Exited (0)"}"#;
        let cs = parse_ps(out);
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].name, "tools");
        assert_eq!(cs[0].id, "deadbeef1234");
    }

    #[test]
    fn a_malformed_line_is_skipped_rather_than_failing_the_listing() {
        let out = concat!(
            "not json at all\n",
            r#"{"ID":"9f2a1b3c4d5e","Names":"web","State":"running"}"#,
            "\n{}\n",
        );
        assert_eq!(parse_ps(out).len(), 1);
    }

    #[test]
    fn an_unread_restart_policy_is_unknown_rather_than_false() {
        // Claiming a container will not come back when we simply failed to read the policy
        // would be a confident lie about the machine's boot behaviour.
        let mut c = Container {
            state: "exited".into(),
            ..Default::default()
        };
        assert_eq!(c.restarts_automatically(), None);

        c.restart_policy = "no".into();
        assert_eq!(c.restarts_automatically(), Some(false));

        for policy in ["always", "unless-stopped", "on-failure"] {
            c.restart_policy = policy.into();
            assert_eq!(c.restarts_automatically(), Some(true), "{policy}");
        }
    }

    #[test]
    fn containers_are_never_protected() {
        // A container is not part of the operating system; blocking its removal would be
        // paternalistic, and the warning about unmounted data is the useful part.
        let running = Container {
            state: "running".into(),
            ..Default::default()
        };
        let stopped = Container {
            state: "exited".into(),
            ..Default::default()
        };
        assert_eq!(classify(&running).tier, SafetyTier::Risky);
        assert_eq!(classify(&stopped).tier, SafetyTier::Risky);
        assert_eq!(classify(&running).headline, "Running");
        assert_eq!(classify(&stopped).headline, "Stopped");
    }

    #[test]
    fn parses_dangling_images_with_binary_units() {
        // Both engines print SI-looking suffixes but compute powers of 1024.
        let out = concat!(
            r#"{"ID":"sha256:abc123","Size":"1.42GB"}"#,
            "\n",
            r#"{"ID":"sha256:def456","Size":"356MB"}"#,
            "\n",
        );
        let imgs = parse_dangling_images(out);
        assert_eq!(imgs.len(), 2);
        assert_eq!(imgs[0].size_bytes, Some((1.42 * 1024f64.powi(3)) as u64));
        assert_eq!(imgs[1].size_bytes, Some(356 * 1024 * 1024));
    }

    #[test]
    fn an_unparseable_image_size_is_unknown_not_zero() {
        let imgs = parse_dangling_images(r#"{"ID":"sha256:abc","Size":"N/A"}"#);
        assert_eq!(imgs.len(), 1);
        assert_eq!(imgs[0].size_bytes, None);
    }

    #[test]
    fn enable_and_disable_map_onto_the_restart_policy() {
        use crate::backend::PackageBackend;

        let backend = Containers::new(Engine::Docker);
        let item = Item {
            id: "docker:container:9f2a1b3c4d5e".into(),
            backend: BackendId::Docker,
            name: "web".into(),
            display_name: None,
            version: None,
            summary: None,
            size_bytes: None,
            install_reason: InstallReason::Manual,
            safety: Safety::default(),
            toggle: ToggleKind::Both,
            is_running: Some(true),
            is_enabled: Some(false),
            usage: Usage::default(),
            depends_on: vec![],
            required_by: vec![],
            is_application: false,
            icon: None,
            category: None,
        };

        let enable = backend.plan(Action::Enable, &item).unwrap();
        assert_eq!(
            enable.command,
            vec![
                "docker",
                "update",
                "--restart",
                "unless-stopped",
                "9f2a1b3c4d5e"
            ]
        );

        let disable = backend.plan(Action::Disable, &item).unwrap();
        assert_eq!(
            disable.command,
            vec!["docker", "update", "--restart", "no", "9f2a1b3c4d5e"]
        );

        // Talking to the socket is a group-membership matter, not a root one.
        assert!(!enable.requires_root);
    }

    #[test]
    fn extracts_the_container_id_but_not_an_images_id() {
        assert_eq!(container_id("docker:container:9f2a"), Some("9f2a"));
        assert_eq!(container_id("podman:container:abcd"), Some("abcd"));
        // An image has no start/stop verbs, so it must not be mistaken for a container.
        assert_eq!(container_id("docker:image:sha256abc"), None);
        assert_eq!(container_id("apt:firefox"), None);
        assert_eq!(image_id("docker:image:sha256abc"), Some("sha256abc"));
        assert_eq!(image_id("docker:container:9f2a"), None);
    }

    fn image_item() -> Item {
        Item {
            id: "docker:image:sha256:330621dd715b".into(),
            backend: BackendId::Docker,
            name: "330621dd715b".into(),
            display_name: Some("Untagged image 330621dd715b".into()),
            version: None,
            summary: None,
            size_bytes: Some(2_233_382_993),
            install_reason: InstallReason::Auto,
            safety: Safety::new(SafetyTier::Safe, "Dangling image", "…"),
            toggle: ToggleKind::None,
            is_running: None,
            is_enabled: None,
            usage: Usage::default(),
            depends_on: vec![],
            required_by: vec![],
            is_application: false,
            icon: None,
            category: None,
        }
    }

    #[test]
    fn a_dangling_image_can_be_removed_and_needs_no_privileges() {
        use crate::backend::PackageBackend;

        let plan = Containers::new(Engine::Docker)
            .plan(Action::Remove, &image_item())
            .unwrap();
        assert_eq!(plan.command, vec!["docker", "rmi", "sha256:330621dd715b"]);
        assert!(!plan.requires_root);
        assert!(!plan.is_blocked());
        // The space it frees is the whole reason to offer it.
        assert_eq!(plan.disk_delta_bytes, Some(-2_233_382_993));
    }

    #[test]
    fn an_image_cannot_be_started_or_stopped() {
        use crate::backend::PackageBackend;

        let backend = Containers::new(Engine::Docker);
        for action in [Action::Start, Action::Stop, Action::Restart, Action::Enable] {
            let err = backend.plan(action, &image_item()).unwrap_err().to_string();
            assert!(err.contains("does not run"), "{action:?}: {err}");
        }
    }

    #[test]
    fn an_image_offers_no_data_choice_but_a_container_does() {
        use crate::backend::PackageBackend;

        let backend = Containers::new(Engine::Docker);

        // Nothing to keep or discard, so no second option is invented.
        let image = backend.removal_options(&image_item());
        assert!(image.purge.is_none());

        let mut container = image_item();
        container.id = "docker:container:9f2a1b3c4d5e".into();
        let opts = backend.removal_options(&container);
        let purge = opts.purge.expect("a container has a volume question");
        assert_eq!(opts.keep.action, Action::Remove);
        assert_eq!(purge.action, Action::Purge);
        // The wording must not overpromise: named volumes survive `--volumes`.
        assert!(purge.detail.contains("Named volumes"), "{}", purge.detail);
        assert!(opts.untouched.unwrap().contains("bind-mounted"));
    }

    #[test]
    fn purging_a_container_adds_the_volumes_flag() {
        use crate::backend::PackageBackend;

        let backend = Containers::new(Engine::Docker);
        let mut item = image_item();
        item.id = "docker:container:9f2a1b3c4d5e".into();

        let keep = backend.plan(Action::Remove, &item).unwrap();
        assert!(!keep.command.contains(&"--volumes".to_string()));
        assert!(!keep.command.contains(&"--force".to_string()));

        let purge = backend.plan(Action::Purge, &item).unwrap();
        assert!(purge.command.contains(&"--volumes".to_string()));
        assert!(!purge.command.contains(&"--force".to_string()));
    }
}

impl crate::backend::PackageBackend for Containers {
    fn id(&self) -> BackendId {
        self.engine.backend_id()
    }

    fn is_available(&self) -> bool {
        self.available
    }

    fn health(&self) -> BackendHealth {
        if !self.available {
            return BackendHealth::Absent;
        }
        // `ps` rather than `version`, because `version` succeeds against a dead daemon by
        // reporting the client's own version — which is exactly how a stopped daemon goes
        // unnoticed.
        match cmd::run(self.engine.binary(), &["ps", "--quiet"]) {
            Ok(r) if r.ok() => BackendHealth::Ready,
            Ok(r) => health_from_error(self.engine, &r.stderr),
            Err(e) => BackendHealth::Error {
                detail: e.to_string(),
            },
        }
    }

    fn list(&self) -> Result<Vec<Item>> {
        let run = cmd::run(
            self.engine.binary(),
            &["ps", "--all", "--no-trunc", "--format", "{{json .}}"],
        )
        .context("listing containers")?;
        if !run.ok() {
            anyhow::bail!(
                "{}",
                health_detail(&health_from_error(self.engine, &run.stderr))
            );
        }

        let mut containers = parse_ps(&run.stdout);
        let ids: Vec<String> = containers.iter().map(|c| c.id.clone()).collect();
        let policies = read_restart_policies(self.engine, &ids);
        for c in &mut containers {
            let short: String = c.id.chars().take(12).collect();
            if let Some(policy) = policies.get(&short) {
                c.restart_policy = policy.clone();
            }
        }

        let backend = self.engine.backend_id();
        let mut items: Vec<Item> = containers
            .iter()
            .map(|c| Item {
                id: format!("{}:container:{}", self.engine.binary(), c.id),
                backend,
                name: c.name.clone(),
                display_name: None,
                version: Some(c.image.clone()),
                summary: Some(if c.ports.is_empty() {
                    c.status.clone()
                } else {
                    format!("{} · {}", c.status, c.ports)
                }),
                // A container's writable layer has a size, but reading it costs a `docker ps
                // --size` that stats every layer and can take many seconds. Left out rather
                // than made the scan slow.
                size_bytes: None,
                install_reason: InstallReason::Manual,
                safety: classify(c),
                // Running now, and comes back on its own — the same two-axis state a systemd
                // unit has, which is why both report `Both`.
                toggle: ToggleKind::Both,
                is_running: Some(c.is_running()),
                is_enabled: c.restarts_automatically(),
                usage: Usage::default(),
                depends_on: Vec::new(),
                required_by: Vec::new(),
                is_application: false,
                icon: None,
                category: None,
            })
            .collect();

        items.extend(self.dangling_images());
        Ok(items)
    }

    fn toggle_support(&self) -> ToggleKind {
        ToggleKind::Both
    }

    fn updates(&self) -> Result<Vec<Update>> {
        // Telling whether a container's image is out of date means pulling its manifest from a
        // registry, which is a network round trip per image and can require credentials.
        // Deliberately not done as part of a scan.
        Ok(Vec::new())
    }

    /// A container's data lives in its writable layer and in any volumes it mounts. `rm` discards
    /// the layer; volumes survive unless `-v` is passed, and named volumes shared with other
    /// containers are never removed by it even then.
    fn removal_options(&self, item: &Item) -> RemovalOptions {
        // An image has no data and no volumes; offering a choice would be inventing one.
        if image_id(&item.id).is_some() {
            return RemovalOptions {
                keep: RemovalOption {
                    action: Action::Remove,
                    label: "Remove image".into(),
                    detail: "Deletes the image layers. Nothing is running from it, so no \
                             container is affected."
                        .into(),
                },
                purge: None,
                untouched: None,
            };
        }

        RemovalOptions {
            keep: RemovalOption {
                action: Action::Remove,
                label: "Remove, keep volumes".into(),
                detail: "Deletes the container and anything written inside it. Data in mounted \
                         volumes — usually the database itself — is kept."
                    .into(),
            },
            purge: Some(RemovalOption {
                action: Action::Purge,
                label: "Remove everything".into(),
                detail: "Deletes the container and its anonymous volumes. Named volumes and \
                         volumes shared with another container are still kept."
                    .into(),
            }),
            untouched: Some(
                "Directories you bind-mounted from your own filesystem are never removed.".into(),
            ),
        }
    }

    fn plan(&self, action: Action, item: &Item) -> Result<ActionPlan> {
        // An image is not a container: it has no start, stop or restart, so it is handled
        // separately rather than being coerced into the container verbs.
        if let Some(image) = image_id(&item.id) {
            return self.image_plan(action, item, image);
        }

        let target = container_id(&item.id)
            .ok_or_else(|| anyhow::anyhow!("`{}` is not a container id", item.id))?;

        let command = match action {
            Action::Start => vec!["start".to_string(), target.into()],
            Action::Stop => vec!["stop".to_string(), target.into()],
            Action::Restart => vec!["restart".to_string(), target.into()],
            // Restart policy is a container's "starts automatically", so enabling and
            // disabling map onto changing it.
            Action::Enable => vec![
                "update".to_string(),
                "--restart".to_string(),
                "unless-stopped".to_string(),
                target.into(),
            ],
            Action::Disable => vec![
                "update".to_string(),
                "--restart".to_string(),
                "no".to_string(),
                target.into(),
            ],
            Action::Remove => vec!["rm".to_string(), target.into()],
            // `--volumes` removes the container's *anonymous* volumes. Named volumes survive,
            // which is why the option's wording says so rather than promising everything.
            Action::Purge => vec!["rm".to_string(), "--volumes".to_string(), target.into()],
            Action::Update => anyhow::bail!(
                "Updating a container means pulling a new image and recreating it, which \
                 discards anything not on a volume. Do that from your compose file."
            ),
        };

        let mut full = vec![self.engine.binary().to_string()];
        full.extend(command);

        Ok(ActionPlan {
            action,
            backend: self.engine.backend_id(),
            target: item.name.clone(),
            will_remove: action
                .is_destructive()
                .then(|| vec![item.name.clone()])
                .unwrap_or_default(),
            will_install: Vec::new(),
            will_upgrade: Vec::new(),
            disk_delta_bytes: item
                .size_bytes
                .filter(|_| action.is_destructive())
                .map(|b| -(b as i64)),
            download_bytes: None,
            protected_casualties: Vec::new(),
            blocked_reason: None,
            command: full,
            // Talking to the socket needs group membership, not root.
            requires_root: false,
            raw_output: format!(
                "{} has no dry-run mode. This plan is built from the container's current \
                 state as reported by `{} ps`.",
                self.engine.binary(),
                self.engine.binary()
            ),
        })
    }
}
