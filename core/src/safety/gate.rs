//! The dry-run gate.
//!
//! Tiering is a heuristic and heuristics are wrong sometimes. So before any destructive
//! action runs, we ask the package manager to simulate it, read back the list of what it
//! would actually touch, and refuse outright if anything protected is in that list.
//!
//! The user is never asked to be the last line of defence against our own
//! misclassification. A blocked action explains exactly what it would have destroyed.

use std::collections::HashMap;

use crate::model::{ActionPlan, SafetyTier};

/// Tier lookup by package name, built from the current scan.
pub type TierMap = HashMap<String, SafetyTier>;

/// Inspect a simulated plan and block it if it would remove anything protected.
///
/// Mutates the plan in place, filling in `protected_casualties` and `blocked_reason`, so
/// that a single object carries both what would happen and our verdict on it.
pub fn apply(plan: &mut ActionPlan, tiers: &TierMap) {
    if !plan.action.is_destructive() {
        return;
    }

    plan.protected_casualties = plan
        .will_remove
        .iter()
        .filter(|name| {
            // Removing the thing the user actually asked for is the point; we only care
            // about collateral. A protected *target* is already refused at the UI layer,
            // and dpkg refuses Essential packages on its own account.
            name.as_str() != plan.target
                && tiers.get(name.as_str()) == Some(&SafetyTier::Protected)
        })
        .cloned()
        .collect();

    if plan.protected_casualties.is_empty() {
        return;
    }

    plan.blocked_reason = Some(describe(plan));
}

/// The message shown in place of the confirm button. Written for someone who does not
/// know what a reverse dependency is.
fn describe(plan: &ActionPlan) -> String {
    let casualties = &plan.protected_casualties;
    let listed: Vec<&str> = casualties.iter().take(4).map(String::as_str).collect();
    let names = listed.join(", ");
    let extra = casualties.len().saturating_sub(listed.len());

    let tail = if extra > 0 {
        format!("{names}, and {extra} more")
    } else {
        names
    };

    format!(
        "Blocked. Removing {} would also remove {}, which {} needed to keep this system \
         working. Nothing has been changed.",
        plan.target,
        tail,
        if casualties.len() == 1 { "is" } else { "are" }
    )
}

/// Whether a plan may be executed. The only place allowed to authorise a destructive
/// command, so that no future code path can accidentally skip the gate.
pub fn is_executable(plan: &ActionPlan) -> bool {
    !plan.is_blocked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Action, BackendId};

    fn plan(target: &str, will_remove: &[&str]) -> ActionPlan {
        ActionPlan {
            action: Action::Remove,
            backend: BackendId::Apt,
            target: target.into(),
            will_remove: will_remove.iter().map(|s| s.to_string()).collect(),
            will_install: vec![],
            will_upgrade: vec![],
            disk_delta_bytes: None,
            download_bytes: None,
            protected_casualties: vec![],
            blocked_reason: None,
            command: vec![],
            requires_root: true,
            raw_output: String::new(),
        }
    }

    fn tiers(pairs: &[(&str, SafetyTier)]) -> TierMap {
        pairs.iter().map(|(n, t)| (n.to_string(), *t)).collect()
    }

    #[test]
    fn blocks_when_a_protected_package_is_collateral() {
        // The scenario that motivated the gate: removing something innocuous drags a
        // desktop-critical package out with it.
        let mut p = plan("some-theme", &["some-theme", "ubuntu-desktop", "gnome-shell"]);
        let t = tiers(&[
            ("some-theme", SafetyTier::Safe),
            ("ubuntu-desktop", SafetyTier::Protected),
            ("gnome-shell", SafetyTier::Protected),
        ]);

        apply(&mut p, &t);

        assert!(p.is_blocked());
        assert!(!is_executable(&p));
        assert_eq!(p.protected_casualties, vec!["ubuntu-desktop", "gnome-shell"]);
        let reason = p.blocked_reason.unwrap();
        assert!(reason.contains("ubuntu-desktop"), "{reason}");
        assert!(reason.contains("Nothing has been changed"), "{reason}");
    }

    #[test]
    fn allows_a_clean_removal() {
        let mut p = plan("orphan-lib", &["orphan-lib"]);
        let t = tiers(&[("orphan-lib", SafetyTier::Safe)]);

        apply(&mut p, &t);

        assert!(!p.is_blocked());
        assert!(is_executable(&p));
        assert!(p.protected_casualties.is_empty());
    }

    #[test]
    fn the_target_itself_is_not_counted_as_collateral() {
        // Deliberately removing a protected package is a decision the user is allowed to
        // make; the gate exists to catch what they did not ask for.
        let mut p = plan("gnome-shell", &["gnome-shell"]);
        let t = tiers(&[("gnome-shell", SafetyTier::Protected)]);

        apply(&mut p, &t);

        assert!(!p.is_blocked());
    }

    #[test]
    fn risky_collateral_is_reported_but_not_blocked() {
        // Risky collateral is the user's call, shown in the confirmation sheet.
        let mut p = plan("app", &["app", "libsomething"]);
        let t = tiers(&[("app", SafetyTier::Safe), ("libsomething", SafetyTier::Risky)]);

        apply(&mut p, &t);

        assert!(!p.is_blocked());
        assert!(p.protected_casualties.is_empty());
    }

    #[test]
    fn unknown_collateral_does_not_block() {
        // A name we have no tier for cannot be proven protected. The confirmation sheet
        // still lists it, so the user sees it either way.
        let mut p = plan("app", &["app", "mystery-package"]);
        apply(&mut p, &tiers(&[("app", SafetyTier::Safe)]));
        assert!(!p.is_blocked());
    }

    #[test]
    fn non_destructive_actions_skip_the_gate_entirely() {
        let mut p = plan("anything", &["ubuntu-desktop"]);
        p.action = Action::Start;
        apply(&mut p, &tiers(&[("ubuntu-desktop", SafetyTier::Protected)]));
        assert!(!p.is_blocked());
    }
}
