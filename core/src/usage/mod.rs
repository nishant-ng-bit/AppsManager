//! Usage signals, read from what the operating system already records.
//!
//! No background daemon and no tracking of our own: everything here comes from files the
//! desktop and the package manager write anyway, so the first launch has real answers
//! rather than an empty database that fills up over a week.
//!
//! The signals are of genuinely different quality and the module is built around admitting
//! that. GNOME keeps a real relevance score and last-seen timestamp for graphical
//! applications, which is trustworthy. Command-line tools have no equivalent anywhere on a
//! stock system — so rather than inventing a number for them, [`Usage::source`] records
//! where a figure came from and the interface stays quiet when there is nothing to say.

use std::collections::{HashMap, HashSet};

use crate::model::Usage;

pub mod atime;

/// GNOME's own record for one application.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GnomeUsage {
    /// GNOME's relevance score. Meaningful only relative to other applications' scores.
    pub score: f64,
    /// Unix seconds. Zero in the file means "never", which is normalised to `None` here.
    pub last_seen: Option<i64>,
}

/// Everything we could learn about usage, indexed for lookup per item.
#[derive(Debug, Default)]
pub struct UsageIndex {
    /// Keyed by `.desktop` file name, e.g. `code.desktop`.
    gnome: HashMap<String, GnomeUsage>,
    /// `.desktop` names the user pinned to their dock.
    favourites: HashSet<String>,
    /// Command basename to the number of documents opened with it.
    documents: HashMap<String, u32>,
}

impl UsageIndex {
    /// Read every available source. Missing or unreadable files are simply absent from the
    /// index — a KDE or Xfce session has no `application_state`, and that is not an error.
    pub fn load() -> Self {
        Self {
            gnome: read_gnome_application_state().unwrap_or_default(),
            favourites: read_favourites(),
            documents: read_recently_used().unwrap_or_default(),
        }
    }

    /// True when no source produced anything, so the interface can distinguish "this app was
    /// never used" from "this desktop keeps no usage records at all".
    pub fn is_empty(&self) -> bool {
        self.gnome.is_empty() && self.documents.is_empty()
    }

    /// Assemble what is known about one item.
    ///
    /// `desktop_ids` and `binaries` come from the package's own file list. `installed_at` is
    /// needed for more than display: it is what makes the access-time signal usable at all
    /// (see [`atime`]).
    pub fn for_item(
        &self,
        desktop_ids: &[String],
        binaries: &[String],
        installed_at: Option<i64>,
    ) -> Usage {
        // A package can ship several launchers — `code` installs both `code.desktop` and
        // `code-url-handler.desktop`. Take the best-attested one.
        let gnome = desktop_ids
            .iter()
            .filter_map(|id| self.gnome.get(id))
            .max_by(|a, b| a.score.total_cmp(&b.score));

        let is_favourite = desktop_ids.iter().any(|id| self.favourites.contains(id));

        let documents_opened = binaries
            .iter()
            .filter_map(|path| path.rsplit('/').next())
            .filter_map(|cmd| self.documents.get(cmd))
            .copied()
            .max();

        // Prefer GNOME's record; it is the only signal here that unambiguously means "the
        // user ran this".
        if let Some(g) = gnome {
            if g.last_seen.is_some() {
                return Usage {
                    last_used: g.last_seen,
                    installed_at,
                    score: Some(g.score),
                    documents_opened,
                    is_favourite,
                    source: Some("GNOME application history".into()),
                    ..Default::default()
                };
            }
        }

        // Fall back to the executable's access time, which is only admissible when it is
        // clearly later than the install.
        let atime = atime::last_access(binaries, installed_at);

        // An item that ships a launcher but is absent from a populated history has, as far as
        // this desktop can tell, never been started. That is the finding worth surfacing —
        // "installed eight months ago, never launched, 890 MB" is what actually prompts
        // someone to reclaim space, and it needs this branch to be reachable.
        //
        // The history can be pruned or reset, so this is treated as a soft signal: it is
        // always shown next to the install date, a pinned favourite overrides it, and it never
        // influences the safety tier.
        let launcher_never_seen = !desktop_ids.is_empty() && !self.gnome.is_empty();

        Usage {
            last_used: atime,
            installed_at,
            score: gnome.map(|g| g.score),
            documents_opened,
            is_favourite,
            source: match (atime, gnome.is_some() || launcher_never_seen) {
                (Some(_), _) => Some("executable access time".into()),
                // Either GNOME knows the item and reports it unused, or it has a launcher and
                // GNOME has never seen it. Both are a real "never".
                (None, true) => Some("GNOME application history".into()),
                // Nothing anywhere records usage for this kind of item — a library has no
                // launcher and no command. Saying so is more honest than "never used".
                (None, false) => None,
            },
            ..Default::default()
        }
    }
}

/// GNOME Shell's application history.
///
/// The old location, the dconf key `/org/gnome/shell/app-usage`, is empty on GNOME 50 —
/// verified on Ubuntu 26.04. The live replacement is this file, and it is the better source
/// anyway because it carries a timestamp as well as a score:
///
/// ```xml
/// <application-state>
///   <context id="">
///     <application id="code.desktop" score="6715.75" last-seen="1787630822"/>
/// ```
fn read_gnome_application_state() -> Option<HashMap<String, GnomeUsage>> {
    let path = dirs_data()?.join("gnome-shell/application_state");
    let xml = std::fs::read_to_string(path).ok()?;
    Some(parse_application_state(&xml))
}

/// Parse the `<application .../>` elements out of GNOME's application-state file.
///
/// A hand-written scan rather than an XML parser: the file is a flat list of self-closing
/// elements with three attributes, written by one known producer. Adding an XML dependency
/// to read it would be more code than this, and there is no nesting to get wrong.
pub fn parse_application_state(xml: &str) -> HashMap<String, GnomeUsage> {
    let mut out = HashMap::new();
    for chunk in xml.split("<application ").skip(1) {
        let Some(element) = chunk.split('>').next() else {
            continue;
        };
        let Some(id) = attribute(element, "id") else {
            continue;
        };
        // A score of zero with last-seen zero is how GNOME records an app it knows about but
        // has never seen run — that is meaningful, so it is kept rather than skipped.
        let score = attribute(element, "score")
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);
        let last_seen = attribute(element, "last-seen")
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|&t| t > 0);
        out.insert(id.to_string(), GnomeUsage { score, last_seen });
    }
    out
}

/// Read one `name="value"` attribute out of an element's text.
fn attribute<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let start = element.find(&needle)? + needle.len();
    let rest = &element[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

/// `$XDG_DATA_HOME`, or its default.
fn dirs_data() -> Option<std::path::PathBuf> {
    if let Ok(dir) = std::env::var("XDG_DATA_HOME") {
        if !dir.is_empty() {
            return Some(dir.into());
        }
    }
    std::env::var("HOME").ok().map(|h| std::path::PathBuf::from(h).join(".local/share"))
}

/// Applications the user pinned to their dock or favourites.
///
/// Used only to *suppress* removal suggestions. Someone who put an application in their dock
/// has told us they want it, and that outranks any inference we might draw from it not having
/// been launched recently.
fn read_favourites() -> HashSet<String> {
    let Ok(run) = crate::cmd::run("gsettings", &["get", "org.gnome.shell", "favorite-apps"])
    else {
        return HashSet::new();
    };
    parse_gsettings_list(&run.stdout)
}

/// Parse a GVariant string array as printed by `gsettings get`:
/// `['brave-browser.desktop', 'code.desktop']`
///
/// An empty array is printed with its type annotation — `@as []` — so the brackets are
/// located rather than trimmed, which would otherwise leave the annotation behind as a
/// spurious entry.
pub fn parse_gsettings_list(value: &str) -> HashSet<String> {
    let Some(open) = value.find('[') else {
        return HashSet::new();
    };
    let Some(close) = value.rfind(']') else {
        return HashSet::new();
    };
    if close <= open {
        return HashSet::new();
    }

    value[open + 1..close]
        .split(',')
        .map(|s| s.trim().trim_matches('\'').trim_matches('"').trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Documents opened per application, from the freedesktop recently-used list.
///
/// A weaker signal than GNOME's history and deliberately treated as such: it counts documents
/// opened, so a browser or an editor scores highly while a perfectly well-used terminal scores
/// nothing. It is reported alongside the other figures, never used on its own to conclude that
/// something is unused.
fn read_recently_used() -> Option<HashMap<String, u32>> {
    let path = dirs_data()?.join("recently-used.xbel");
    let xml = std::fs::read_to_string(path).ok()?;
    Some(parse_recently_used(&xml))
}

/// Parse `<bookmark:application .../>` elements, summing `count` per command.
///
/// ```xml
/// <bookmark:application name="Image Viewer" exec="&apos;eog %u&apos;" modified="…" count="3"/>
/// ```
/// The `exec` attribute is XML-escaped and holds a full command line, so it is unescaped and
/// reduced to the executable's basename to match against a package's binaries.
pub fn parse_recently_used(xml: &str) -> HashMap<String, u32> {
    let mut out: HashMap<String, u32> = HashMap::new();
    for chunk in xml.split("<bookmark:application ").skip(1) {
        let Some(element) = chunk.split("/>").next() else {
            continue;
        };
        let Some(exec) = attribute(element, "exec") else {
            continue;
        };
        let count = attribute(element, "count")
            .and_then(|c| c.parse::<u32>().ok())
            .unwrap_or(1);

        // `&apos;gio open %u&apos;` → `gio`
        let command = exec
            .replace("&apos;", "")
            .replace("&quot;", "")
            .trim()
            .split_whitespace()
            .next()
            .map(|c| c.rsplit('/').next().unwrap_or(c).to_string());

        if let Some(command) = command.filter(|c| !c.is_empty()) {
            *out.entry(command).or_insert(0) += count;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verbatim from `~/.local/share/gnome-shell/application_state` on GNOME 50.
    const APPLICATION_STATE: &str = r#"<?xml version="1.0"?>
<application-state>
  <context id="">
    <application id="antigravity.desktop" score="6715.75" last-seen="1787630822"/>
    <application id="appsmanager.desktop" score="0" last-seen="0"/>
    <application id="org.gnome.TextEditor.desktop" score="61.035530090332031" last-seen="1787629092"/>
    <application id="google-chrome.desktop" score="259.34375" last-seen="1787340545"/>
  </context>
</application-state>
"#;

    #[test]
    fn parses_gnome_application_history() {
        let map = parse_application_state(APPLICATION_STATE);
        assert_eq!(map.len(), 4);

        let anti = map.get("antigravity.desktop").unwrap();
        assert_eq!(anti.last_seen, Some(1_787_630_822));
        assert!((anti.score - 6715.75).abs() < 1e-6);
    }

    #[test]
    fn a_last_seen_of_zero_means_never_not_the_epoch() {
        // GNOME writes 0 for an application it knows about but has not seen run. Taking that
        // literally would report every such app as last used in January 1970.
        let map = parse_application_state(APPLICATION_STATE);
        let never = map.get("appsmanager.desktop").unwrap();
        assert_eq!(never.last_seen, None);
        assert_eq!(never.score, 0.0);
    }

    #[test]
    fn gnome_history_is_preferred_over_access_time() {
        let index = UsageIndex {
            gnome: parse_application_state(APPLICATION_STATE),
            ..Default::default()
        };
        let usage = index.for_item(&["antigravity.desktop".into()], &[], Some(1_780_000_000));
        assert_eq!(usage.last_used, Some(1_787_630_822));
        assert_eq!(usage.source.as_deref(), Some("GNOME application history"));
    }

    #[test]
    fn the_best_attested_launcher_wins_when_a_package_ships_several() {
        // `code` installs both code.desktop and code-url-handler.desktop; the handler is
        // rarely the one with history.
        let xml = r#"<application-state><context id="">
            <application id="code-url-handler.desktop" score="0" last-seen="0"/>
            <application id="code.desktop" score="900.5" last-seen="1787630000"/>
        </context></application-state>"#;
        let index = UsageIndex { gnome: parse_application_state(xml), ..Default::default() };
        let usage = index.for_item(
            &["code-url-handler.desktop".into(), "code.desktop".into()],
            &[],
            None,
        );
        assert_eq!(usage.last_used, Some(1_787_630_000));
    }

    #[test]
    fn an_app_gnome_knows_but_has_never_seen_is_reported_as_never_used() {
        let index = UsageIndex {
            gnome: parse_application_state(APPLICATION_STATE),
            ..Default::default()
        };
        let usage = index.for_item(&["appsmanager.desktop".into()], &[], Some(1_780_000_000));
        assert_eq!(usage.last_used, None);
        // A source is set, so this is a genuine "never" rather than an absence of data.
        assert!(usage.source.is_some());
        assert!(usage.never_used());
    }

    #[test]
    fn an_item_no_source_covers_is_unknown_rather_than_unused() {
        // A library has no launcher and no executable. Claiming it was "never used" would be
        // meaningless; `never_used` must stay false so the interface says nothing.
        let index = UsageIndex::default();
        let usage = index.for_item(&[], &[], Some(1_780_000_000));
        assert_eq!(usage.source, None);
        assert!(!usage.never_used());
    }

    #[test]
    fn a_launcher_absent_from_a_populated_history_counts_as_never_launched() {
        // The headline finding: `vlc` ships a launcher, GNOME has 25 entries and none of them
        // is vlc, so this desktop has no record of it ever being started.
        let index = UsageIndex {
            gnome: parse_application_state(APPLICATION_STATE),
            ..Default::default()
        };
        let usage = index.for_item(&["vlc_vlc.desktop".into()], &[], Some(1_775_534_883));
        assert_eq!(usage.last_used, None);
        assert!(usage.never_used());
    }

    #[test]
    fn a_launcher_is_not_judged_when_no_history_exists_at_all() {
        // On KDE or Xfce there is no application_state. Concluding "never launched" from an
        // absent file would condemn every application on the system.
        let index = UsageIndex::default();
        let usage = index.for_item(&["vlc_vlc.desktop".into()], &[], Some(1_775_534_883));
        assert_eq!(usage.source, None);
        assert!(!usage.never_used());
    }

    #[test]
    fn favourites_are_recorded_and_suppress_the_unused_claim() {
        let index = UsageIndex {
            gnome: parse_application_state(APPLICATION_STATE),
            favourites: ["appsmanager.desktop".to_string()].into_iter().collect(),
            ..Default::default()
        };
        let usage = index.for_item(&["appsmanager.desktop".into()], &[], Some(1_780_000_000));
        assert!(usage.is_favourite);
        // Pinned to the dock is the user telling us they want it, whatever the history says.
        assert!(!usage.never_used());
    }

    #[test]
    fn parses_the_recently_used_list() {
        let xml = concat!(
            r#"<bookmark:application name="gnome-shell" exec="&apos;gio open %u&apos;" count="1"/>"#,
            r#"<bookmark:application name="Image Viewer" exec="&apos;eog %u&apos;" count="3"/>"#,
            r#"<bookmark:application name="Brave" exec="&apos;/usr/bin/brave-browser-stable %U&apos;" count="4"/>"#,
            r#"<bookmark:application name="Image Viewer" exec="&apos;eog %U&apos;" count="2"/>"#,
        );
        let map = parse_recently_used(xml);
        // Counts accumulate across entries for the same command, including %u/%U variants.
        assert_eq!(map.get("eog"), Some(&5));
        assert_eq!(map.get("gio"), Some(&1));
        // An absolute path is reduced to its basename so it matches a package's file list.
        assert_eq!(map.get("brave-browser-stable"), Some(&4));
    }

    #[test]
    fn document_counts_are_matched_by_binary_basename() {
        let index = UsageIndex {
            documents: [("eog".to_string(), 5u32)].into_iter().collect(),
            ..Default::default()
        };
        let usage = index.for_item(&[], &["/usr/bin/eog".into()], None);
        assert_eq!(usage.documents_opened, Some(5));
    }

    #[test]
    fn parses_the_gsettings_favourites_array() {
        let list = parse_gsettings_list(
            "['brave-browser.desktop', 'org.gnome.Nautilus.desktop', 'code.desktop']\n",
        );
        assert_eq!(list.len(), 3);
        assert!(list.contains("code.desktop"));
        // An empty array must not yield a single empty entry.
        assert!(parse_gsettings_list("@as []").is_empty());
        assert!(parse_gsettings_list("[]").is_empty());
    }
}
