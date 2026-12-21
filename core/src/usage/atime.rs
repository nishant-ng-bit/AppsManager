//! Last-access time as a usage signal, and the large caveat attached to it.
//!
//! For a graphical application GNOME records real usage. For a command-line tool nothing on a
//! stock system does, and the executable's access time is the only thing left. It is a weak
//! signal, and this module exists to make the weakness explicit rather than to hide it behind
//! a confident-looking timestamp.
//!
//! **It over-reports.** Installing or upgrading a package reads its files, as do backup tools,
//! search indexers, `updatedb`, and antivirus scanners. Verified on this machine: `acl` was
//! reinstalled at 08:52:03, and `/usr/bin/getfacl` reports an access time of exactly
//! 08:52:03 — the install, not a use. Presenting that as "last used today" would be a
//! fabrication, and it is precisely the sort of number that makes a tool untrustworthy.
//!
//! **It also under-reports.** Linux mounts default to `relatime`, which only updates the
//! access time when the existing one is older than the modification time or more than 24 hours
//! stale. Day resolution is the best available, and some filesystems are mounted `noatime`, in
//! which case there is no signal at all.
//!
//! The mitigation is to accept the reading only when it is clearly later than the install, and
//! to report it as what it is.

/// How long after installation an access is still assumed to be part of the install.
///
/// Package installation, its triggers, and the `ldconfig` and man-page indexing that follow can
/// span a few minutes on a slow disk. An hour is comfortably beyond that while still admitting
/// a genuine use on the day of install.
const INSTALL_GRACE_SECS: i64 = 3600;

/// The most recent credible access time across a package's executables.
///
/// Returns `None` when there is nothing to go on, which the caller must treat as "unknown"
/// rather than "never used".
///
/// # Callers must not pass shared dispatcher symlinks
///
/// Access time is read through symlinks, because `/usr/bin/vim` is normally a link and the
/// target is the file that actually gets read. That is right for `update-alternatives`, where
/// each link resolves to a distinct binary — and wrong for any scheme where many links resolve
/// to *one* file. `/snap/bin` is exactly that: every wrapper points at `/usr/bin/snap`, so
/// passing them would report every snap as used whenever any snap ran. The snap backend
/// therefore passes no binaries at all.
pub fn last_access(binaries: &[String], installed_at: Option<i64>) -> Option<i64> {
    let newest = binaries
        .iter()
        .filter_map(|path| access_time(path))
        .max()?;

    match installed_at {
        // Indistinguishable from the install having touched the file, so it tells us nothing.
        Some(installed) if newest <= installed + INSTALL_GRACE_SECS => None,
        _ => Some(newest),
    }
}

/// Access time of one path, in Unix seconds.
fn access_time(path: &str) -> Option<i64> {
    use std::os::unix::fs::MetadataExt;
    // `metadata` follows symlinks, which is what we want: `/usr/bin/vim` is usually a link and
    // the target is the file that actually gets read.
    std::fs::metadata(path).ok().map(|m| m.atime())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A file we can stat, so the tests exercise the real syscall path rather than a mock.
    fn temp_file() -> (std::path::PathBuf, String) {
        let path = std::env::temp_dir().join(format!(
            "appsmanager-atime-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(b"x").unwrap();
        let as_string = path.to_string_lossy().into_owned();
        (path, as_string)
    }

    #[test]
    fn an_access_within_the_install_window_is_discarded() {
        // The verified failure mode: reinstalling `acl` set getfacl's access time to the
        // install second, which would otherwise read as "used today".
        let (path, s) = temp_file();
        let now = access_time(&s).unwrap();
        assert_eq!(last_access(&[s.clone()], Some(now)), None);
        // Also when the install is recorded slightly after the access, as clock granularity
        // between the two sources can produce.
        assert_eq!(last_access(&[s.clone()], Some(now + 5)), None);
        std::fs::remove_file(path).ok();
    }

    #[test]
    fn an_access_well_after_the_install_is_accepted() {
        let (path, s) = temp_file();
        let now = access_time(&s).unwrap();
        // Installed a week ago, accessed just now.
        let installed = now - 7 * 86_400;
        assert_eq!(last_access(&[s.clone()], Some(installed)), Some(now));
        std::fs::remove_file(path).ok();
    }

    #[test]
    fn the_newest_binary_wins() {
        // A package like `git` ships a dozen executables; the user having run any one of them
        // counts.
        let (path_a, a) = temp_file();
        let (path_b, b) = temp_file();
        let expected = [&a, &b].iter().filter_map(|p| access_time(p)).max().unwrap();
        let installed = expected - 86_400;
        assert_eq!(last_access(&[a, b], Some(installed)), Some(expected));
        std::fs::remove_file(path_a).ok();
        std::fs::remove_file(path_b).ok();
    }

    #[test]
    fn missing_or_absent_binaries_yield_unknown_not_never() {
        assert_eq!(last_access(&[], Some(0)), None);
        assert_eq!(
            last_access(&["/nonexistent/appsmanager/test".to_string()], Some(0)),
            None
        );
    }

    #[test]
    fn without_an_install_time_the_reading_is_taken_at_face_value() {
        // Backends that cannot report an install date still get something, and the caller
        // labels it as the weaker source.
        let (path, s) = temp_file();
        let now = access_time(&s).unwrap();
        assert_eq!(last_access(&[s.clone()], None), Some(now));
        std::fs::remove_file(path).ok();
    }
}
