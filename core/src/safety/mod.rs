//! Safety classification.
//!
//! Two independent layers, because either alone is insufficient:
//!
//! 1. **Tiering** from package-manager metadata, in this module. Fast, covers everything,
//!    and drives what the UI shows before the user commits to anything.
//! 2. **The dry-run gate** in [`gate`], which asks the package manager itself what a
//!    removal would really do and refuses to proceed if a protected package is caught in
//!    the blast radius. This is what protects the user when layer 1 gets it wrong.
//!
//! The cardinal rule is that absence of evidence is never treated as evidence of safety:
//! anything we cannot positively clear lands in [`SafetyTier::Risky`].

use crate::model::{InstallReason, Safety, SafetyTier};

pub mod gate;

/// Everything the tiering rules need to know about one apt package.
pub struct AptFacts<'a> {
    pub name: &'a str,
    /// dpkg `Priority`: `required`, `important`, `standard`, `optional`, `extra`.
    pub priority: &'a str,
    /// dpkg `Essential: yes`. Removing one of these is refused by dpkg itself.
    pub essential: bool,
    pub section: &'a str,
    pub install_reason: InstallReason,
    /// How many installed packages depend on this one.
    pub reverse_dep_count: usize,
    /// Reachable from the desktop metapackage through hard dependencies.
    pub in_desktop_closure: bool,
    /// Removed already, with only configuration files left on disk.
    pub is_residual: bool,
}

/// Classify one apt package.
///
/// Rules are evaluated most-severe first and short-circuit, so the reason shown to the
/// user is the strongest one rather than an arbitrary one.
pub fn classify_apt(f: &AptFacts) -> Safety {
    if f.is_residual {
        return Safety::new(
            SafetyTier::Safe,
            "Leftover configuration",
            "Already removed — only leftover configuration files remain on disk.",
        );
    }

    if f.essential {
        return Safety::new(
            SafetyTier::Protected,
            "Essential to the OS",
            "Marked Essential by the distribution. dpkg itself refuses to remove it \
             without an explicit override.",
        );
    }

    if is_boot_critical(f.name, f.section) {
        return Safety::new(
            SafetyTier::Protected,
            "Needed to boot",
            "Needed to boot. Removing it can leave the machine unable to start, with no \
             way to undo the change from inside the running system.",
        );
    }

    if f.priority == "required" {
        return Safety::new(
            SafetyTier::Protected,
            "Required by the OS",
            "Priority: required — part of the minimal set of packages the system needs \
             in order to function at all.",
        );
    }

    if f.in_desktop_closure {
        return Safety::new(
            SafetyTier::Protected,
            "Your desktop needs it",
            "Required by your desktop environment. Removing it would break the \
             graphical session, including the ability to log in.",
        );
    }

    if f.reverse_dep_count > 0 {
        let noun = if f.reverse_dep_count == 1 { "package" } else { "packages" };
        return Safety::new(
            SafetyTier::Risky,
            format!("{} packages need it", f.reverse_dep_count),
            format!(
                "{} installed {noun} depend on this. Removing it would take them too.",
                f.reverse_dep_count
            ),
        );
    }

    if matches!(f.priority, "important" | "standard") {
        return Safety::new(
            SafetyTier::Risky,
            "Part of a standard install",
            format!(
                "Priority: {} — expected to be present on a standard install of this \
                 distribution, even though nothing currently depends on it.",
                f.priority
            ),
        );
    }

    match f.install_reason {
        // The one positively-safe case: apt pulled it in for something else, and that
        // something else is gone.
        InstallReason::Auto => Safety::new(
            SafetyTier::Safe,
            "Unused dependency",
            "Installed automatically as a dependency, and nothing needs it any more.",
        ),
        InstallReason::Manual => Safety::new(
            SafetyTier::Risky,
            "You installed it",
            "You installed this deliberately. Nothing depends on it, so removal is \
             technically clean — but only you know whether you still want it.",
        ),
        _ => Safety::new(
            SafetyTier::Risky,
            "Not assessed",
            "Not enough information to confirm this is safe to remove.",
        ),
    }
}

/// Packages the machine needs in order to boot.
///
/// This is a name-and-section rule, which deserves justification given that a pattern
/// list is exactly what this module replaced. The difference is direction: the old code
/// used patterns to decide what was *critical* and treated everything unmatched as safe,
/// so every gap became a dangerous false negative. Here patterns only ever *escalate* to
/// `Protected`, on top of a metadata-driven baseline. A gap costs us caution, never
/// safety.
///
/// The rule is necessary because metadata genuinely does not cover this. Verified on
/// Ubuntu 26.04: `linux-image-generic`, `linux-generic`, `initramfs-tools` and
/// `grub-common` are all `Priority: optional`, not `Essential`, and absent from the
/// desktop dependency closure. Metadata alone rates them removable — and a simulated
/// `apt-get remove 3cpio` on this machine really does pull the running kernel and
/// initramfs out with it.
pub fn is_boot_critical(name: &str, section: &str) -> bool {
    // The kernel and its modules live in their own section.
    if section == "kernel" || section.ends_with("/kernel") {
        return true;
    }

    const BOOT_PREFIXES: &[&str] = &[
        "linux-image",
        "linux-headers",
        "linux-modules",
        "linux-firmware",
        "linux-generic",
        "linux-lowlatency",
        "linux-base",
        "initramfs-tools",
        "dracut",
        "grub",
        "shim",
        "systemd-boot",
        "plymouth",
        "cryptsetup-initramfs",
        "zfs-initramfs",
        "btrfs-progs",
    ];
    if BOOT_PREFIXES.iter().any(|p| name.starts_with(p)) {
        return true;
    }

    // CPU microcode is loaded by the bootloader; a missing update can mean an unstable
    // or unbootable machine on affected hardware.
    const BOOT_EXACT: &[&str] = &[
        "efibootmgr",
        "mokutil",
        "amd64-microcode",
        "intel-microcode",
        "os-prober",
    ];
    BOOT_EXACT.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A package with no distinguishing signals at all.
    fn bare<'a>(name: &'a str) -> AptFacts<'a> {
        AptFacts {
            name,
            priority: "optional",
            essential: false,
            section: "utils",
            install_reason: InstallReason::Manual,
            reverse_dep_count: 0,
            in_desktop_closure: false,
            is_residual: false,
        }
    }

    #[test]
    fn unknown_packages_default_to_risky_never_safe() {
        // The inversion that fixes the old engine, where anything unrecognised fell
        // through to SAFE.
        let mut f = bare("mystery");
        f.install_reason = InstallReason::Unknown;
        assert_eq!(classify_apt(&f).tier, SafetyTier::Risky);
    }

    #[test]
    fn accountsservice_is_never_safe() {
        // The concrete regression: the old regex list rated this removable, and removing
        // it costs you the ability to log in to GNOME. It is in the desktop closure and
        // has reverse dependencies, so either rule alone should catch it.
        let mut f = bare("accountsservice");
        f.section = "admin";
        f.in_desktop_closure = true;
        f.reverse_dep_count = 3;
        assert_eq!(classify_apt(&f).tier, SafetyTier::Protected);
    }

    #[test]
    fn essential_packages_are_protected() {
        let mut f = bare("bash");
        f.essential = true;
        // Even with every other signal pointing at "removable".
        f.install_reason = InstallReason::Auto;
        assert_eq!(classify_apt(&f).tier, SafetyTier::Protected);
    }

    #[test]
    fn priority_required_is_protected() {
        let mut f = bare("libc-bin");
        f.priority = "required";
        f.install_reason = InstallReason::Auto;
        assert_eq!(classify_apt(&f).tier, SafetyTier::Protected);
    }

    #[test]
    fn kernel_packages_are_protected_despite_optional_priority() {
        // Verified metadata on Ubuntu 26.04: optional priority, not essential, not in the
        // desktop closure. Only the boot-critical rule saves these.
        for (name, section) in [
            ("linux-image-generic", "kernel"),
            ("linux-generic", "kernel"),
            ("initramfs-tools", "utils"),
            ("grub-common", "admin"),
            ("grub-efi-amd64", "admin"),
            ("amd64-microcode", "non-free-firmware/admin"),
        ] {
            let mut f = bare(name);
            f.section = section;
            f.install_reason = InstallReason::Auto;
            assert_eq!(
                classify_apt(&f).tier,
                SafetyTier::Protected,
                "{name} must be protected"
            );
        }
    }

    #[test]
    fn a_package_with_dependents_is_risky() {
        let mut f = bare("libfoo1");
        f.reverse_dep_count = 12;
        let s = classify_apt(&f);
        assert_eq!(s.tier, SafetyTier::Risky);
        assert!(s.reasons[0].contains("12"), "{:?}", s.reasons);
    }

    #[test]
    fn an_orphaned_auto_dependency_is_the_one_clearly_safe_case() {
        let mut f = bare("libleftover0");
        f.install_reason = InstallReason::Auto;
        assert_eq!(classify_apt(&f).tier, SafetyTier::Safe);
    }

    #[test]
    fn a_manual_package_with_no_dependents_stays_risky() {
        // Technically clean to remove, but only the user knows if they still want it, so
        // we decline to call it "safe".
        let f = bare("some-app-i-installed");
        assert_eq!(classify_apt(&f).tier, SafetyTier::Risky);
    }

    #[test]
    fn residual_config_is_safe_to_purge() {
        let mut f = bare("docker-desktop");
        f.is_residual = true;
        assert_eq!(classify_apt(&f).tier, SafetyTier::Safe);
    }

    #[test]
    fn residual_wins_even_for_a_boot_critical_name() {
        // An old kernel whose files are already gone is exactly what we want purged.
        let mut f = bare("linux-image-6.8.0-31-generic");
        f.section = "kernel";
        f.is_residual = true;
        assert_eq!(classify_apt(&f).tier, SafetyTier::Safe);
    }

    #[test]
    fn important_and_standard_priorities_are_risky() {
        for p in ["important", "standard"] {
            let mut f = bare("adduser");
            f.priority = p;
            f.install_reason = InstallReason::Auto;
            assert_eq!(classify_apt(&f).tier, SafetyTier::Risky, "priority {p}");
        }
    }

    #[test]
    fn tier_escalation_keeps_the_more_cautious_verdict() {
        assert_eq!(
            SafetyTier::Safe.escalate(SafetyTier::Protected),
            SafetyTier::Protected
        );
        assert_eq!(SafetyTier::Risky.escalate(SafetyTier::Safe), SafetyTier::Risky);
        assert_eq!(SafetyTier::default(), SafetyTier::Risky);
    }
}
