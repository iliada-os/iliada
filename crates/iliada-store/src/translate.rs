//! Apps that aren't in agora yet: Iliada builds them from
//! Debian's package on this computer (the Package Translator,
//! `iliada-ingest serve`), as an ordinary sandboxed `.app`.
//!
//! Asking for one adds `debian = "<package>"` to the app list; the
//! translator notices within seconds, builds it and reports how it went in
//! its status file. Most apps work this way; some don't (they need things a
//! sandboxed app doesn't get), and the status says so.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use iliada_applist::value;
use iliada_bundle::Bundle;
use iliada_catalog::AppEntry;
pub use iliada_ingest::appstream::DebianApp;
use iliada_ingest::serve::key_of_debian;
pub use iliada_ingest::serve::{BuildState, BuildStatus};
use iliada_types::lang::either;

/// The translator's cache folder (its app list and statuses are readable by
/// everyone). `ILIADA_INGEST_CACHE` overrides it (development).
pub fn cache_dir() -> PathBuf {
    std::env::var_os("ILIADA_INGEST_CACHE").map(PathBuf::from).unwrap_or_else(|| "/var/cache/iliada-ingest".into())
}

/// Changes whenever a build does.
pub fn status_file() -> PathBuf {
    cache_dir().join(iliada_ingest::serve::STATUS_FILE)
}

/// Those from their makers that are being downloaded and set up, whoever
/// asked: agora before it was closed, Homer or `iliada install`.
pub fn makers_on_the_way() -> Vec<&'static str> {
    on_the_way(&iliada_ingest::serve::read_status(&cache_dir()))
}

fn on_the_way(all: &iliada_ingest::serve::Statuses) -> Vec<&'static str> {
    let busy = |url: &str| all.get(url).is_some_and(|s| matches!(s.state, BuildState::Queued | BuildState::Building));
    FROM_MAKER.iter().map(|m| m.url).filter(|url| busy(url)).collect()
}

/// Desktop apps Debian has (empty until the translator has fetched the list),
/// without those named like an app this computer already has: GNOME's Text
/// Editor is not offered next to Iliada's own Text Editor.
pub fn debian_apps() -> Vec<DebianApp> {
    let apps: Vec<DebianApp> = std::fs::read(cache_dir().join(iliada_ingest::appstream::APPS_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    without_names(apps, &app_names(&data_dirs()))
}

/// Whether agora has this app already, by its name or by the package it is
/// made from: Debian's "Aisleriot Solitaire" is agora's Solitaire.
pub fn in_agora(agora: &[AppEntry], app: &DebianApp) -> bool {
    agora.iter().any(|a| {
        a.name.eq_ignore_ascii_case(&app.name) || a.id.strip_prefix("org.debian.").is_some_and(|p| p == app.package)
    })
}

fn without_names(mut apps: Vec<DebianApp>, names: &BTreeSet<String>) -> Vec<DebianApp> {
    apps.retain(|a| !names.contains(&a.name.to_lowercase()));
    apps
}

/// Where desktop apps are listed (`XDG_DATA_DIRS`).
fn data_dirs() -> Vec<PathBuf> {
    let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let dirs = if dirs.is_empty() { "/usr/local/share:/usr/share".to_owned() } else { dirs };
    std::env::split_paths(&dirs).filter(|d| d.is_absolute()).collect()
}

/// The names (lower case) of the apps people see in Applications.
fn app_names(dirs: &[PathBuf]) -> BTreeSet<String> {
    dirs.iter()
        .flat_map(|d| std::fs::read_dir(d.join("applications")).into_iter().flatten().flatten())
        .filter(|e| e.path().extension().is_some_and(|x| x == "desktop"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter_map(|text| shown_name(&text))
        .map(|n| n.to_lowercase())
        .collect()
}

/// A desktop entry's name, unless it is hidden from Applications.
fn shown_name(entry: &str) -> Option<String> {
    let mut name = None;
    let mut in_entry = false;
    for line in entry.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        match line.split_once('=').map(|(k, v)| (k.trim(), v.trim())) {
            Some(("Name", v)) => name = Some(v.to_owned()),
            Some(("NoDisplay" | "Hidden", "true")) => return None,
            Some(("Type", t)) if t != "Application" => return None,
            _ => {}
        }
    }
    name
}

/// The name people type for an app: "GNU Image Manipulation Program" is
/// `gnu-image-manipulation-program`.
fn short(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

/// The app someone means: its package, its name, or its name with dashes.
pub fn find<'a>(apps: &'a [DebianApp], typed: &str) -> Option<&'a DebianApp> {
    let t = typed.trim().to_lowercase();
    apps.iter()
        .find(|a| a.package == t)
        .or_else(|| apps.iter().find(|a| a.name.to_lowercase() == t || short(&a.name) == t))
}

/// Apps whose name, package or summary mention `word` (names first).
pub fn search<'a>(apps: &'a [DebianApp], word: &str) -> Vec<&'a DebianApp> {
    let w = word.trim().to_lowercase();
    if w.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, &DebianApp)> = apps
        .iter()
        .filter_map(|a| {
            let rank = if a.name.to_lowercase().contains(&w) || a.package.contains(&w) {
                0
            } else if a.summary.to_lowercase().contains(&w) {
                1
            } else {
                return None;
            };
            Some((rank, a))
        })
        .collect();
    hits.sort_by_key(|(rank, a)| (*rank, a.name.len()));
    hits.into_iter().map(|(_, a)| a).collect()
}

/// Where building `package` stands (`None`: never asked for).
pub fn status(package: &str) -> Option<BuildStatus> {
    iliada_ingest::serve::read_status(&cache_dir()).remove(&key_of_debian(package))
}

/// Asks the translator to build `package`: adds it to the app list.
/// `false`: it was asked for already.
pub fn request(app_list: &Path, package: &str) -> Result<bool> {
    let valid = !package.is_empty()
        && package.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+-.".contains(c));
    if !valid {
        bail!("{package:?} is not a Debian package name");
    }
    let new = iliada_applist::edit(app_list, |aot| {
        if aot.iter().any(|t| t.get("debian").and_then(|v| v.as_str()) == Some(package)) {
            return Ok(false);
        }
        let mut t = iliada_applist::Table::new();
        t["debian"] = value(package);
        aot.push(t);
        Ok(true)
    })?;
    if !new {
        try_again_if_failed(app_list, &key_of_debian(package))?;
    }
    Ok(new)
}

/// Asked for before, but it failed (or never started): the translator
/// tries again when the app list changes, so mark it changed.
fn try_again_if_failed(app_list: &Path, key: &str) -> Result<()> {
    let now = iliada_ingest::serve::read_status(&cache_dir()).remove(key);
    if now.is_some_and(|s| s.state != BuildState::Failed) {
        return Ok(());
    }
    std::fs::File::options()
        .append(true)
        .open(app_list)
        .and_then(|f| f.set_modified(std::time::SystemTime::now()))
        .with_context(|| format!("asking again in {}", app_list.display()))
}

pub use iliada_ingest::maker::{FROM_MAKER, FromMaker, Kind};

/// Those whose makers have one for this computer's processor.
pub fn makers() -> impl Iterator<Item = &'static FromMaker> {
    FROM_MAKER.iter().filter(|_| std::env::consts::ARCH == "x86_64")
}

/// Whether someone looking for `query` (in small letters) means this app.
pub fn is_looked_for(app: &FromMaker, query: &str) -> bool {
    let q = query.trim();
    let kind: &[&str] = match app.kind {
        Kind::Browser => &["browser"],
        Kind::Developer => &["code", "coding", "programming", "developer", "ide", "editor"],
        Kind::Chat => &["chat", "messages", "messaging", "messenger", "μηνυματα", "συνομιλια"],
        Kind::Mail => &["mail", "email", "e-mail", "αλληλογραφια", "ταχυδρομειο"],
        Kind::Passwords => &["password", "passwords", "password manager", "κωδικοι", "κωδικος"],
        Kind::Music => &["music", "songs", "podcast", "podcasts", "μουσικη", "τραγουδια"],
    };
    !q.is_empty()
        && (app.name.to_lowercase().contains(q) || app.names.iter().any(|n| n.contains(q)) || kind.contains(&q))
}

pub fn from_maker(typed: &str) -> Option<&'static FromMaker> {
    let t = typed.trim().to_lowercase();
    FROM_MAKER.iter().find(|a| a.names.contains(&t.as_str()) || a.name.to_lowercase() == t)
}

/// Asks the translator to build an app from its maker's download (`url =`
/// in the app list). `false`: it was asked for already.
pub fn request_url(app_list: &Path, url: &str) -> Result<bool> {
    if !url.starts_with("https://") {
        bail!("{url:?} is not an https address");
    }
    let new = iliada_applist::edit(app_list, |aot| {
        if aot.iter().any(|t| t.get("url").and_then(|v| v.as_str()) == Some(url)) {
            return Ok(false);
        }
        let mut t = iliada_applist::Table::new();
        t["url"] = value(url);
        aot.push(t);
        Ok(true)
    })?;
    if !new {
        try_again_if_failed(app_list, url)?;
    }
    Ok(new)
}

/// Where an app comes from that this computer builds.
#[derive(Debug, Clone, Copy)]
pub enum BuiltFrom<'a> {
    /// Its maker's own download.
    Url(&'a str),
    /// Debian's package.
    Debian(&'a str),
}

impl BuiltFrom<'_> {
    fn key(self) -> String {
        match self {
            BuiltFrom::Url(url) => url.to_owned(),
            BuiltFrom::Debian(package) => key_of_debian(package),
        }
    }

    /// Whether the app is in the folder `apps` now.
    fn is_in(self, apps: &Path) -> bool {
        let id = match self {
            BuiltFrom::Url(_) => None,
            BuiltFrom::Debian(package) => {
                let mut entry = iliada_applist::Table::new();
                entry["debian"] = value(package);
                iliada_applist::entry_id(&entry)
            }
        };
        let all = std::fs::read_dir(apps).into_iter().flatten().flatten().map(|e| e.path());
        all.filter(|p| p.extension().is_some_and(|x| x == "app")).filter_map(|p| Bundle::open(p).ok()).any(|b| {
            match self {
                BuiltFrom::Url(url) => b.provenance.is_some_and(|p| p.source.url == url),
                BuiltFrom::Debian(_) => id.as_deref() == Some(b.info.id.as_str()),
            }
        })
    }

    fn ask(self, app_list: &Path) -> Result<bool> {
        match self {
            BuiltFrom::Url(url) => request_url(app_list, url),
            BuiltFrom::Debian(package) => request(app_list, package),
        }
    }

    fn take_off(self, app_list: &Path) -> Result<bool> {
        let (field, from) = match self {
            BuiltFrom::Url(url) => ("url", url),
            BuiltFrom::Debian(package) => ("debian", package),
        };
        iliada_applist::edit(app_list, |aot| {
            let before = aot.len();
            aot.retain(|t| t.get(field).and_then(|v| v.as_str()) != Some(from));
            Ok(aot.len() != before)
        })
    }
}

/// Has the translator build an app, and returns when it is in `apps`.
///
/// Built before is not enough: it may have gone to the Trash since. Then it
/// is taken off the list until the translator has forgotten it, and asked
/// for again.
pub async fn install(
    apps: &Path,
    app_list: &Path,
    from: BuiltFrom<'_>,
    limit: Duration,
    on_state: &(dyn Fn(BuildState) + Sync),
) -> Result<()> {
    if from.is_in(apps) {
        return Ok(());
    }
    let key = from.key();
    let now = || iliada_ingest::serve::read_status(&cache_dir()).remove(&key);
    let mut new = from.ask(app_list)?;
    if !new && was_removed(now().as_ref()) {
        from.take_off(app_list)?;
        // iliada-appd takes the removed app off the list too, within two
        // seconds: not the new entry.
        tokio::time::sleep(Duration::from_secs(3)).await;
        let start = std::time::Instant::now();
        while now().is_some() && start.elapsed() < Duration::from_secs(60) {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        new = from.ask(app_list)?;
    }
    wait_key(&key, !new, limit, on_state).await
}

/// Whether an app that is not there now had been built.
fn was_removed(status: Option<&BuildStatus>) -> bool {
    status.is_some_and(|s| s.state == BuildState::Installed)
}

async fn wait_key(key: &str, again: bool, limit: Duration, on_state: &(dyn Fn(BuildState) + Sync)) -> Result<()> {
    let start = std::time::Instant::now();
    let mut last = None;
    // A status older than the request belongs to an earlier try, except
    // when asked again: then it is built, or being built, already (a
    // failure was tried again by the request).
    let asked = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .saturating_sub(5);
    loop {
        let now = iliada_ingest::serve::read_status(&cache_dir()).remove(key);
        if let Some(s) = now.filter(|s| answers(s, asked, again)) {
            if last != Some(s.state) {
                on_state(s.state);
                last = Some(s.state);
            }
            match s.state {
                BuildState::Installed => return Ok(()),
                BuildState::Failed => {
                    bail!("{}", explain(s.error.as_deref().unwrap_or("")))
                }
                _ => {}
            }
        }
        if start.elapsed() > limit {
            bail!(either(
                "it is taking long; it keeps building in the background and appears in Applications when ready",
                "αργεί· συνεχίζεται στο παρασκήνιο και θα εμφανιστεί στις Εφαρμογές μόλις είναι έτοιμη"
            ));
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// Whether a status answers a request made at `asked` (seconds).
fn answers(s: &BuildStatus, asked: u64, again: bool) -> bool {
    s.time >= asked || (again && s.state != BuildState::Failed)
}

/// The translator's error, in words a person can use.
pub fn explain(error: &str) -> String {
    if error.contains("not in index") {
        return either("Debian has no package by that name", "το Debian δεν έχει πακέτο με αυτό το όνομα").into();
    }
    if error.contains("fetching") || error.contains("dns") || error.contains("connect") {
        return either(
            "Debian's servers could not be reached; check the internet connection",
            "οι διακομιστές του Debian δεν απαντούν· ελέγξτε τη σύνδεση στο διαδίκτυο",
        )
        .into();
    }
    iliada_types::say!("it could not be made into an app ({error})", "δεν ήταν δυνατό να γίνει εφαρμογή ({error})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debian_apps_named_like_ours_are_not_offered() {
        let dir = tempfile::tempdir().unwrap();
        let apps = dir.path().join("applications");
        std::fs::create_dir_all(&apps).unwrap();
        let entry = |file: &str, body: &str| std::fs::write(apps.join(file), body).unwrap();
        entry("edit.desktop", "[Desktop Entry]\nType=Application\nName=Text Editor\nName[el]=Κειμενογράφος\n");
        entry("hidden.desktop", "[Desktop Entry]\nName=Calculator\nNoDisplay=true\n");
        entry("action.desktop", "[Desktop Entry]\nName=Files\n[Desktop Action new]\nName=Paint\n");
        entry("notes.txt", "[Desktop Entry]\nName=Notes\n");
        let names = app_names(&[dir.path().to_owned(), dir.path().join("missing")]);
        assert_eq!(names, BTreeSet::from(["files".to_owned(), "text editor".to_owned()]));

        let app = |name: &str| DebianApp {
            package: name.to_lowercase().replace(' ', "-"),
            name: name.to_owned(),
            id: String::new(),
            summary: String::new(),
            categories: Vec::new(),
        };
        let left = without_names(vec![app("Text Editor"), app("Calculator"), app("Paint")], &names);
        assert_eq!(left.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Calculator", "Paint"]);
    }

    #[test]
    fn chrome_is_found_by_the_names_people_use() {
        for typed in ["Google Chrome", "chrome", " Chrome ", "google-chrome"] {
            assert_eq!(from_maker(typed).map(|m| m.name), Some("Google Chrome"), "{typed}");
        }
        assert!(from_maker("Chromium").is_none());
        let chrome = &FROM_MAKER[0];
        assert!(["chrome", "google chrome", "goog", "browser"].iter().all(|q| is_looked_for(chrome, q)));
        assert!(["", "chromium", "calculator"].iter().all(|q| !is_looked_for(chrome, q)));
    }

    #[test]
    fn apps_for_writing_code_are_found() {
        for (typed, name) in [
            ("VS Code", "Visual Studio Code"),
            ("vscode", "Visual Studio Code"),
            ("cursor", "Cursor"),
            ("Codex", "ChatGPT"),
            ("chatgpt", "ChatGPT"),
        ] {
            assert_eq!(from_maker(typed).map(|m| m.name), Some(name), "{typed}");
        }
        let found = |q: &str| FROM_MAKER.iter().filter(|m| is_looked_for(m, q)).count();
        assert_eq!(found("programming"), 3);
        assert_eq!(found("browser"), 5);
        assert_eq!((found("music"), found("μουσικη")), (1, 1));
        assert_eq!((found("messenger"), found("μηνυματα")), (5, 5));
        assert_eq!((found("email"), found("passwords")), (1, 1));
        assert_eq!(from_maker("edge").map(|m| m.name), Some("Microsoft Edge"));
        assert_eq!(from_maker("Spotify").map(|m| m.name), Some("Spotify"));
    }

    #[test]
    fn an_app_agora_has_is_known_by_its_package_too() {
        let agora: Vec<AppEntry> = serde_json::from_value(serde_json::json!([
            { "id": "org.debian.aisleriot", "name": "Solitaire", "summary": "", "category": "Games", "version": "1" },
            { "id": "org.debian.vlc-bin", "name": "VLC", "summary": "", "category": "Media", "version": "1" },
        ]))
        .unwrap();
        let app = |package: &str, name: &str| DebianApp {
            package: package.to_owned(),
            name: name.to_owned(),
            id: String::new(),
            summary: String::new(),
            categories: Vec::new(),
        };
        assert!(in_agora(&agora, &app("aisleriot", "Aisleriot Solitaire")));
        assert!(in_agora(&agora, &app("vlc", "vlc")));
        assert!(!in_agora(&agora, &app("pegsolitaire", "Peg Solitaire")));
    }

    #[test]
    fn an_app_on_its_way_is_known_whoever_asked() {
        let st = |state| BuildStatus { state, error: None, time: 1 };
        let states = [BuildState::Building, BuildState::Installed, BuildState::Queued, BuildState::Failed];
        let all = FROM_MAKER.iter().zip(states).map(|(m, s)| (m.url.to_owned(), st(s))).collect();
        assert_eq!(on_the_way(&all), [FROM_MAKER[0].url, FROM_MAKER[2].url]);
        assert!(on_the_way(&Default::default()).is_empty());
    }

    #[test]
    fn asking_again_takes_an_earlier_build_but_not_an_earlier_failure() {
        let st = |state, time| BuildStatus { state, error: None, time };
        // A new request: only what happened since.
        assert!(!answers(&st(BuildState::Installed, 90), 100, false));
        assert!(answers(&st(BuildState::Failed, 100), 100, false));
        // Asked again: built or building already counts.
        assert!(answers(&st(BuildState::Installed, 90), 100, true));
        assert!(answers(&st(BuildState::Building, 90), 100, true));
        // An old failure was tried again: wait for that try.
        assert!(!answers(&st(BuildState::Failed, 90), 100, true));
        assert!(answers(&st(BuildState::Failed, 120), 100, true));
    }

    fn app(package: &str, name: &str, summary: &str) -> DebianApp {
        DebianApp {
            package: package.into(),
            id: format!("org.example.{package}"),
            name: name.into(),
            summary: summary.into(),
            categories: vec![],
        }
    }

    #[test]
    fn apps_are_found_by_package_name_or_dashed_name() {
        let apps = vec![
            app("krita", "Krita", "Digital painting"),
            app("gimp", "GNU Image Manipulation Program", "Edit images"),
        ];
        assert_eq!(find(&apps, "krita").unwrap().package, "krita");
        assert_eq!(find(&apps, "Krita").unwrap().package, "krita");
        assert_eq!(find(&apps, "gnu-image-manipulation-program").unwrap().package, "gimp");
        assert!(find(&apps, "photoshop").is_none());
        let hits = search(&apps, "paint");
        assert_eq!(hits.len(), 1);
        assert!(search(&apps, "").is_empty());
    }

    #[test]
    fn requests_add_one_entry_and_keep_the_file() {
        let p = std::env::temp_dir().join(format!("iliada-translate-{}.toml", std::process::id()));
        std::fs::write(&p, "# my apps\n[[watch]]\nstore = \"org.debian.vlc\"\n").unwrap();
        assert!(request(&p, "krita").unwrap());
        assert!(!request(&p, "krita").unwrap(), "asked once");
        assert!(request(&p, "Krita; rm -rf /").is_err());
        let text = std::fs::read_to_string(&p).unwrap();
        std::fs::remove_file(&p).unwrap();
        assert!(text.starts_with("# my apps"));
        assert_eq!(text.matches("debian = \"krita\"").count(), 1);
    }

    #[test]
    fn an_app_counts_as_installed_only_while_it_is_there() {
        use iliada_bundle::{BundleLayout, Permissions, Provenance, SourceRecord};
        let d = tempfile::tempdir().unwrap();
        let url = "https://dl.example.org/browser_current_amd64.deb";
        let (maker, debian) = (BuiltFrom::Url(url), BuiltFrom::Debian("browser"));
        assert!(!maker.is_in(d.path()) && !debian.is_in(d.path()));

        let l = BundleLayout::in_dir(d.path(), "Browser");
        l.create_dirs().unwrap();
        std::fs::write(l.executables().join("x"), "").unwrap();
        let info = iliada_bundle::Info {
            id: iliada_types::AppId::new("org.debian.browser").unwrap(),
            name: "Browser".into(),
            version: "1".into(),
            executable: "x".into(),
            entry: None,
            args: vec![],
            env: Default::default(),
            icon: None,
            runtime: "iliada-base-1".into(),
            isolation: iliada_bundle::IsolationTier::Namespace,
            network: false,
            categories: vec![],
            mime_types: vec![],
            search: None,
        };
        let from = Provenance {
            generator: "t".into(),
            created_at: 0,
            source: SourceRecord { url: url.into(), sha256: "0".into(), format: "deb".into() },
            packages: vec![],
            libraries: vec![],
        };
        Bundle::write_manifests(&l, &info, &Permissions::default(), Some(&from)).unwrap();
        assert!(maker.is_in(d.path()) && debian.is_in(d.path()));
        assert!(
            !BuiltFrom::Url("https://example.org/x.deb").is_in(d.path()) && !BuiltFrom::Debian("x").is_in(d.path())
        );

        // Not there, and built before: it was removed.
        let st = |state| BuildStatus { state, error: None, time: 1 };
        assert!(was_removed(Some(&st(BuildState::Installed))));
        assert!(!was_removed(Some(&st(BuildState::Building))) && !was_removed(None));

        // Its entries go, the others stay.
        let list = d.path().join("apps.toml");
        let entry = format!("[[watch]]\nurl = \"{url}\"\n");
        std::fs::write(&list, format!("{entry}{entry}id = \"org.debian.browser\"\n[[watch]]\ndebian = \"jq\"\n"))
            .unwrap();
        assert!(!maker.ask(&list).unwrap_or(false), "it is on the list");
        assert!(maker.take_off(&list).unwrap() && !maker.take_off(&list).unwrap());
        assert!(std::fs::read_to_string(&list).unwrap().contains("jq"));
        assert!(maker.ask(&list).unwrap() && !debian.take_off(&list).unwrap());
    }

    #[test]
    fn errors_read_plainly() {
        assert_eq!(explain("krita not in index"), "Debian has no package by that name");
        assert!(explain("odd").contains("could not be made into an app"));
        iliada_types::lang::with(true, || {
            assert_eq!(explain("krita not in index"), "το Debian δεν έχει πακέτο με αυτό το όνομα");
            assert!(explain("dns").starts_with("οι διακομιστές"));
        });
    }
}
