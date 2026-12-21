//! A local inventory only. Flatpak owns shared runtimes, updates and removal.
use super::PackageBackend;
use crate::cmd;
use crate::model::*;
use anyhow::{bail, ensure, Result};

pub struct Flatpak;

const COLUMNS: &str =
    "--columns=application,arch,branch,origin,version,runtime,size,name,installation";

impl PackageBackend for Flatpak {
    fn id(&self) -> BackendId {
        BackendId::Flatpak
    }
    fn is_available(&self) -> bool {
        cmd::have("flatpak")
    }
    fn health(&self) -> BackendHealth {
        BackendHealth::Ready
    }
    fn list(&self) -> Result<Vec<Item>> {
        let output = cmd::run_with_env(
            "flatpak",
            &["list", "--app", COLUMNS],
            &[("LC_ALL", "C.UTF-8")],
        )?;
        parse(output.stdout_or_err("flatpak list")?)
    }
    fn updates(&self) -> Result<Vec<Update>> {
        Ok(vec![])
    }
    fn plan(&self, _: Action, _: &Item) -> Result<ActionPlan> {
        bail!("Flatpak inventory is read-only. Manage this app in a Flatpak software center.")
    }
}

// Flatpak uses GLib's decimal display units. A displayed size is approximate and
// may include shared objects, so never treat it as a removal estimate.
fn bytes(value: &str) -> Option<u64> {
    let mut fields = value.split_whitespace();
    let count: f64 = fields.next()?.parse().ok()?;
    let unit = match fields.next()? {
        "B" | "byte" | "bytes" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    let size = count * unit;
    (fields.next().is_none() && size.is_finite() && (0.0..u64::MAX as f64).contains(&size))
        .then(|| size.round() as u64)
}

fn parse(output: &str) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        let fields: Vec<_> = line.split('\t').map(str::trim).collect();
        let [app, arch, branch, origin, version, runtime, size, name, installation] = fields[..]
        else {
            bail!("Unexpected columns from flatpak list. Check your Flatpak version.");
        };
        ensure!(
            [app, arch, branch, installation]
                .iter()
                .all(|s| !s.is_empty() && !s.contains('/')),
            "Incomplete Flatpak application reference."
        );
        let location = format!("{installation}/{app}/{arch}/{branch}");
        let mut summary = format!("{branch} · {arch}");
        if !origin.is_empty() {
            summary.push_str(&format!(" · {origin}"));
        }
        items.push(Item {
            id: format!("flatpak:{location}"),
            backend: BackendId::Flatpak,
            name: app.into(),
            display_name: (!name.is_empty()).then(|| name.into()),
            version: (!version.is_empty()).then(|| version.into()),
            summary: Some(summary),
            size_bytes: bytes(size),
            install_reason: InstallReason::Unknown,
            safety: Safety::new(
                SafetyTier::Protected,
                "Read only",
                "Use Flatpak to change this installation. Runtimes may be shared between apps.",
            ),
            toggle: ToggleKind::None,
            is_running: None,
            is_enabled: None,
            usage: Usage::default(),
            depends_on: (!runtime.is_empty())
                .then(|| runtime.into())
                .into_iter()
                .collect(),
            required_by: vec![],
            is_application: true,
            icon: None,
            category: None,
        });
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    const APP: &str = "org.example.Notes\tx86_64\tstable\tflathub\t2.4\torg.example.Platform/x86_64/25\t12.5 MB\tNotes\tuser";

    #[test]
    fn scopes_and_branches_do_not_collapse() {
        let rows = parse(&format!(
            "{APP}\n{}\n{}",
            APP.replace("user", "system"),
            APP.replace("stable", "beta")
        ))
        .unwrap();
        let ids: std::collections::HashSet<_> = rows.iter().map(|item| &item.id).collect();
        assert_eq!(ids.len(), 3);
        assert_eq!(rows[0].size_bytes, Some(12_500_000));
        assert_eq!(rows[0].depends_on, ["org.example.Platform/x86_64/25"]);
        assert_eq!(rows[0].display_name.as_deref(), Some("Notes"));
    }

    #[test]
    fn blank_optional_fields_and_unavailable_sizes_are_valid() {
        let row = parse("org.test.App\taarch64\tstable\t\t\t\t—\t\tsystem")
            .unwrap()
            .remove(0);
        assert!(row.version.is_none() && row.size_bytes.is_none() && row.depends_on.is_empty());
        assert_eq!(bytes("2.3\u{a0}GB"), Some(2_300_000_000));
        assert_eq!(bytes("NaN MB"), None);
        assert_eq!(bytes("-3 kB"), None);
        assert!(parse("").unwrap().is_empty());
    }

    #[test]
    fn malformed_output_is_reported() {
        assert!(parse("unexpected output").is_err());
        assert!(parse(&APP.replace("x86_64", "")).is_err());
    }

    #[test]
    fn flatpak_cannot_prepare_a_mutation() {
        let row = parse(APP).unwrap().remove(0);
        assert_eq!(row.safety.tier, SafetyTier::Protected);
        for action in [Action::Remove, Action::Purge, Action::Update, Action::Start] {
            assert!(Flatpak.plan(action, &row).is_err());
        }
    }
}
