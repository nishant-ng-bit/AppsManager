use super::*;
use crate::{cmd, model::*};
use serde_json::Value;

pub struct DevPackages;
impl DevPackages {
    pub fn new() -> Self {
        Self
    }
}

fn package(backend: BackendId, name: &str, version: Option<&str>) -> Item {
    let manager = matches!(
        name,
        "npm" | "pnpm" | "corepack" | "yarn" | "pipx" | "rustup" | "cargo"
    );
    Item {
        id: format!("{}:{name}", backend.label()),
        backend,
        name: name.into(),
        display_name: None,
        version: version.map(str::to_owned),
        summary: Some(format!("Global {} tool", backend.label())),
        size_bytes: None,
        install_reason: InstallReason::Manual,
        safety: if manager {
            Safety::new(
                SafetyTier::Protected,
                "Package manager",
                "Other tools rely on this package manager.",
            )
        } else {
            Safety::new(
                SafetyTier::Risky,
                "Shared tool",
                "Removing this tool may break scripts or projects that call it.",
            )
        },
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

impl PackageBackend for DevPackages {
    fn id(&self) -> BackendId {
        BackendId::Npm
    }
    fn is_available(&self) -> bool {
        ["npm", "cargo", "pnpm", "pipx"].into_iter().any(cmd::have)
    }
    fn health(&self) -> BackendHealth {
        BackendHealth::Ready
    }
    fn list(&self) -> Result<Vec<Item>> {
        let mut items = vec![];
        for backend in [BackendId::Npm, BackendId::Pnpm, BackendId::Pipx] {
            let tool = backend.label();
            if !cmd::have(tool) {
                continue;
            }
            let args: &[&str] = match backend {
                BackendId::Pipx => &["list", "--json"],
                BackendId::Pnpm => &["list", "-g", "--depth", "0", "--json"],
                _ => &["list", "-g", "--depth=0", "--json"],
            };
            let run = cmd::run(tool, args)?;
            let Ok(v) = serde_json::from_str::<Value>(&run.stdout) else {
                continue;
            };
            if let Some(envs) = v["venvs"].as_object() {
                for (name, data) in envs {
                    items.push(package(
                        backend,
                        name,
                        data.pointer("/metadata/main_package/package_version")
                            .and_then(Value::as_str),
                    ));
                }
            }
            let roots = v
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(&v));
            for root in roots {
                if let Some(deps) = root["dependencies"].as_object() {
                    for (name, data) in deps {
                        items.push(package(backend, name, data["version"].as_str()));
                    }
                }
            }
        }
        if cmd::have("cargo") {
            for line in cmd::run("cargo", &["install", "--list"])?.stdout.lines() {
                if let Some((name, version)) =
                    line.strip_suffix(':').and_then(|l| l.split_once(" v"))
                {
                    items.push(package(BackendId::Cargo, name, Some(version)));
                }
            }
        }
        Ok(items)
    }
    fn updates(&self) -> Result<Vec<Update>> {
        Ok(vec![])
    }
    fn plan(&self, action: Action, item: &Item) -> Result<ActionPlan> {
        let name = &item.name;
        anyhow::ensure!(
            !name.is_empty()
                && !name.starts_with(['-', '.'])
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"@/._-".contains(&b))
                && !name.contains("..")
                && (!name.contains('/')
                    || (name.starts_with('@') && name.matches('/').count() == 1)),
            "Unrecognized package name"
        );
        anyhow::ensure!(
            item.safety.tier != SafetyTier::Protected,
            "This tool is protected."
        );
        let args = match (item.backend, action) {
            (BackendId::Npm, Action::Remove) => {
                vec!["npm", "uninstall", "-g", "--ignore-scripts", "--", name]
            }
            (BackendId::Npm, Action::Update) => {
                vec!["npm", "update", "-g", "--ignore-scripts", "--", name]
            }
            (BackendId::Pnpm, Action::Remove) => {
                vec!["pnpm", "remove", "-g", "--ignore-scripts", name]
            }
            (BackendId::Pnpm, Action::Update) => {
                vec!["pnpm", "update", "-g", "--ignore-scripts", name]
            }
            (BackendId::Pipx, Action::Remove) => vec!["pipx", "uninstall", name],
            (BackendId::Pipx, Action::Update) => vec!["pipx", "upgrade", name],
            (BackendId::Cargo, Action::Remove) => vec!["cargo", "uninstall", name],
            _ => anyhow::bail!("This action is unavailable for this package."),
        };
        Ok(ActionPlan {
            action,
            backend: item.backend,
            target: name.clone(),
            will_remove: if action.is_destructive() {
                vec![name.clone()]
            } else {
                vec![]
            },
            will_upgrade: if action == Action::Update {
                vec![name.clone()]
            } else {
                vec![]
            },
            will_install: vec![],
            disk_delta_bytes: None,
            download_bytes: None,
            protected_casualties: vec![],
            blocked_reason: None,
            command: args.into_iter().map(str::to_owned).collect(),
            requires_root: false,
            raw_output: String::new(),
        })
    }
}

#[test]
fn dev_actions_are_scoped() {
    let backend = DevPackages;
    let tool = package(BackendId::Npm, "@example/tool", None);
    assert!(!tool.is_application);
    assert!(backend.plan(Action::Enable, &tool).is_err());
    assert_eq!(
        backend.plan(Action::Update, &tool).unwrap().command[1],
        "update"
    );
    for name in ["npm", "--all", "../other"] {
        assert!(backend
            .plan(Action::Remove, &package(BackendId::Npm, name, None))
            .is_err());
    }
}
