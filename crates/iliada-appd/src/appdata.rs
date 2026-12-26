//! An app's own data goes with it.
//!
//! A sandboxed app keeps everything of its own (settings, caches, sign-ins)
//! in one folder, `~/.local/share/iliada/apps/<id>`, and this person's
//! permission answers for it in `~/.config/iliada/permissions.toml`. When
//! the app leaves Applications (dragged to the Trash, or `iliada remove`),
//! both go to this person's Trash as one item, "Krita data". Emptying the
//! Trash deletes them; while they are in the Trash, putting the app back or
//! installing it again brings them back.
//!
//! Each person's own service ([`check`], run every few seconds) does this
//! for their data. Nothing is ever deleted here: data only moves to the
//! Trash, and only for an app this service saw installed and then missing
//! twice in a row (an update replaces a bundle in an instant).
//!
//! In the Trash, the item is a folder holding `app` (the app's id),
//! `data` (its folder) and `permissions` (the answers). The Trash shows an
//! item by its original name, so that original path is
//! `~/.local/share/iliada/removed/<App> data`: restoring the item from the
//! Trash puts it there, and the next check moves everything back once the
//! app is installed.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use iliada_bundle::Bundle;
use iliada_bundle::policy::{Key, Value};
use iliada_bundle::trash::{move_to_trash, percent_decode, percent_encode, unused};
use serde::{Deserialize, Serialize};

/// Where everything is, for one person.
#[derive(Debug, Clone)]
pub struct Paths {
    /// `/Applications`.
    pub applications: PathBuf,
    /// The apps' data folders (`~/.local/share/iliada/apps`).
    pub data: PathBuf,
    /// Where an item restored from the Trash lands (`~/.local/share/iliada/removed`).
    pub removed: PathBuf,
    /// This person's Trash (`~/.local/share/Trash`).
    pub trash: PathBuf,
    /// What this service has seen installed (`~/.local/state/iliada/installed-apps.json`).
    pub state: PathBuf,
    /// This person's settings (`~/.config`).
    pub config: PathBuf,
}

impl Paths {
    /// The usual places for the person running this.
    pub fn for_this_person(applications: PathBuf) -> Result<Self> {
        let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
        let xdg = |var: &str, default: &str| {
            std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(default))
        };
        let data_home = xdg("XDG_DATA_HOME", ".local/share");
        let state_home = xdg("XDG_STATE_HOME", ".local/state");
        let config = xdg("XDG_CONFIG_HOME", ".config");
        Ok(Self {
            applications,
            data: data_home.join("iliada/apps"),
            removed: data_home.join("iliada/removed"),
            trash: data_home.join("Trash"),
            state: state_home.join("iliada/installed-apps.json"),
            config,
        })
    }
}

/// Permission answers: read and changed by [`check`]. The real one is the
/// person's permissions file; tests use a map.
pub trait Answers {
    fn take(&mut self, app: &str) -> Result<Vec<(Key, Value)>>;
    fn put_back(&mut self, app: &str, answers: &[(Key, Value)]) -> Result<()>;
}

/// The person's permissions file (`~/.config/iliada/permissions.toml`).
#[derive(Debug)]
pub struct PermissionsFile;

impl Answers for PermissionsFile {
    fn take(&mut self, app: &str) -> Result<Vec<(Key, Value)>> {
        let mut p = iliada_bundle::policy::Policy::load();
        let answers = p.answers_of(app);
        if !answers.is_empty() {
            let apps = iliada_bundle::policy::installed_programs();
            p.edit(&apps, |p| {
                p.reset(Some(app));
                Ok(())
            })
            .map_err(anyhow::Error::msg)?;
        }
        Ok(answers)
    }

    fn put_back(&mut self, app: &str, answers: &[(Key, Value)]) -> Result<()> {
        if answers.is_empty() {
            return Ok(());
        }
        let apps = iliada_bundle::policy::installed_programs();
        iliada_bundle::policy::Policy::load()
            .edit(&apps, |p| {
                p.restore_answers(app, answers);
                Ok(())
            })
            .map_err(anyhow::Error::msg)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    /// Apps seen installed: id → name.
    installed: BTreeMap<String, String>,
    /// Apps found missing at the last check (gone if still missing now).
    #[serde(default)]
    missing: BTreeSet<String>,
}

/// What one check did, by app name.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub trashed: Vec<String>,
    pub restored: Vec<String>,
}

/// The installed apps (id → name), or `None` when Applications can't be
/// read or holds a bundle that can't be opened: then nobody can tell what
/// was removed, so nothing is.
fn installed(applications: &Path) -> Option<BTreeMap<String, String>> {
    let mut apps = BTreeMap::new();
    for e in fs::read_dir(applications).ok()? {
        let path = e.ok()?.path();
        if path.extension().is_none_or(|x| x != "app") {
            continue;
        }
        let b = Bundle::open(&path).ok()?;
        apps.insert(b.info.id.to_string(), b.info.name.clone());
    }
    Some(apps)
}

/// Look once: move the data of apps that are gone to the Trash, and bring
/// back the data of apps that are back.
pub fn check(paths: &Paths, answers: &mut dyn Answers, greek: bool) -> Result<Report> {
    let mut report = Report::default();
    let Some(now) = installed(&paths.applications) else { return Ok(report) };
    let first_time = !paths.state.exists();
    let mut state: State = match fs::read(&paths.state) {
        Ok(b) => serde_json::from_slice(&b).unwrap_or_default(),
        Err(_) => State::default(),
    };

    let mut missing = BTreeSet::new();
    for (id, name) in state.installed.clone() {
        if now.contains_key(&id) {
            continue;
        }
        if !state.missing.contains(&id) {
            missing.insert(id);
            continue;
        }
        if trash_app_data(paths, answers, &id, &name, greek)? {
            report.trashed.push(name);
        }
        forget_choices(paths, &id)?;
        state.installed.remove(&id);
    }
    state.missing = missing;

    for (id, name) in &now {
        let new = state.installed.insert(id.clone(), name.clone()).is_none();
        if new && !first_time && !paths.data.join(id).exists() {
            take_out_of_trash(paths, id)?;
        }
    }

    // Items restored from the Trash, by this service or by the person.
    for e in fs::read_dir(&paths.removed).into_iter().flatten().flatten() {
        let item = e.path();
        let Ok(id) = fs::read_to_string(item.join("app")) else { continue };
        let id = id.trim();
        if let Some(name) = now.get(id)
            && put_back(paths, answers, &item, id)?
        {
            report.restored.push(name.clone());
        }
    }

    write_atomically(&paths.state, &serde_json::to_vec_pretty(&state)?)?;
    Ok(report)
}

/// Take a removed app out of the dock, and stop opening files and links with
/// it: its icon stayed there and did nothing, and it was still the default
/// browser.
fn forget_choices(paths: &Paths, id: &str) -> Result<()> {
    let launcher = format!("{}{id}", iliada_bundle::DESKTOP_ENTRY_PREFIX);
    let cosmic = paths.config.join("cosmic");
    let dock = fs::read_to_string(cosmic.join(DOCK).join("v1/favorites")).ok();
    if let Some(left) = dock.and_then(|d| without_in_dock(&d, &launcher)) {
        iliada_types::cosmic::write_key(&cosmic, DOCK, 1, "favorites", &left).context("changing the dock")?;
    }
    let defaults = paths.config.join("mimeapps.list");
    let chosen = fs::read_to_string(&defaults).ok();
    if let Some(left) = chosen.and_then(|c| without_default(&c, &format!("{launcher}.desktop"))) {
        write_atomically(&defaults, left.as_bytes()).context("changing the default apps")?;
    }
    Ok(())
}

/// The dock's settings.
const DOCK: &str = "com.system76.CosmicAppList";

/// The dock's list (COSMIC's RON list of launcher ids) without `id`; `None`
/// when it is not there.
fn without_in_dock(favorites: &str, id: &str) -> Option<String> {
    let quoted = format!("\"{id}\"");
    let at = favorites.find(&quoted)?;
    let (before, after) = (&favorites[..at], &favorites[at + quoted.len()..]);
    let after = after.strip_prefix(',').unwrap_or(after);
    // Its line goes with it.
    let after = match (before.trim_end_matches([' ', '\t']).ends_with('\n'), after.strip_prefix('\n')) {
        (true, Some(next)) => return Some(format!("{}{next}", before.trim_end_matches([' ', '\t']))),
        _ => after,
    };
    Some(format!("{before}{after}"))
}

/// `mimeapps.list` without the app `launcher`; `None` when it is not there.
fn without_default(list: &str, launcher: &str) -> Option<String> {
    let mut found = false;
    let mut out = String::new();
    for line in list.lines() {
        let kept = match line.split_once('=') {
            Some((kind, apps)) if !line.starts_with(['#', '[']) && apps.split(';').any(|a| a.trim() == launcher) => {
                found = true;
                let rest: Vec<&str> = apps.split(';').filter(|a| !a.is_empty() && a.trim() != launcher).collect();
                if rest.is_empty() {
                    continue;
                }
                format!("{kind}={}", rest.join(";"))
            }
            _ => line.to_owned(),
        };
        out.push_str(&kept);
        out.push('\n');
    }
    found.then_some(out)
}

/// The item's name in the Trash.
fn item_name(app: &str, greek: bool) -> String {
    let app = app.replace('/', "-");
    if greek { format!("Δεδομένα {app}") } else { format!("{app} data") }
}

/// Move an app's data folder and permission answers to the Trash as one
/// item. False when the app had neither.
fn trash_app_data(paths: &Paths, answers: &mut dyn Answers, id: &str, name: &str, greek: bool) -> Result<bool> {
    let data = paths.data.join(id);
    let has_data = data.exists();
    let taken = answers.take(id)?;
    // An app that never ran has no folder, and "ask" is no decision: nothing
    // of the person's to keep, so no "Mines data" in the Trash.
    if !has_data && taken.iter().all(|(_, v)| *v == Value::Ask) {
        return Ok(false);
    }
    // Gather the item where a restore would put it back.
    fs::create_dir_all(&paths.removed)?;
    let item = unused(&paths.removed, &item_name(name, greek), |p| p.exists());
    fs::create_dir(&item)?;
    fs::write(item.join("app"), format!("{id}\n"))?;
    let mut lines = String::new();
    for (k, v) in &taken {
        lines.push_str(&format!("{} = {}\n", k.name(), v.name()));
    }
    fs::write(item.join("permissions"), lines)?;
    if has_data {
        fs::rename(&data, item.join("data")).with_context(|| format!("moving {}", data.display()))?;
    }
    move_to_trash(&paths.trash, &item).with_context(|| format!("moving {} to the Trash", item.display())).map(|_| true)
}

/// Put an item restored from the Trash back in place: the data folder
/// (unless the app has made a new one since) and the answers.
fn put_back(paths: &Paths, answers: &mut dyn Answers, item: &Path, id: &str) -> Result<bool> {
    let dest = paths.data.join(id);
    let data = item.join("data");
    if data.exists() {
        if dest.exists() {
            // The app started afresh meanwhile; keep the item for the person.
            return Ok(false);
        }
        fs::create_dir_all(&paths.data)?;
        fs::rename(&data, &dest)?;
    }
    let kept: Vec<(Key, Value)> = fs::read_to_string(item.join("permissions"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(" = ")?;
            Some((Key::parse(k.trim())?, Value::parse(v.trim())?))
        })
        .collect();
    answers.put_back(id, &kept)?;
    fs::remove_dir_all(item)?;
    Ok(true)
}

/// Bring back an app's item from the Trash (the newest, if several), to
/// where [`check`] puts it back in place.
fn take_out_of_trash(paths: &Paths, id: &str) -> Result<()> {
    let removed = percent_encode(&paths.removed.to_string_lossy());
    let info = paths.trash.join("info");
    let mut found: Vec<(String, PathBuf, String)> = Vec::new();
    for e in fs::read_dir(&info).into_iter().flatten().flatten() {
        let Ok(text) = fs::read_to_string(e.path()) else { continue };
        let field = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(str::to_owned);
        let (Some(path), Some(date)) = (field("Path="), field("DeletionDate=")) else { continue };
        if !path.starts_with(&format!("{removed}/")) {
            continue;
        }
        let Some(stem) = e.file_name().to_string_lossy().strip_suffix(".trashinfo").map(str::to_owned) else {
            continue;
        };
        let files = paths.trash.join("files").join(&stem);
        if fs::read_to_string(files.join("app")).is_ok_and(|a| a.trim() == id) {
            found.push((date, e.path(), path));
        }
    }
    found.sort();
    let Some((_, info_file, path)) = found.pop() else { return Ok(()) };
    let stem = info_file.file_stem().context("no name")?.to_owned();
    let original = PathBuf::from(percent_decode(&path));
    let name = original.file_name().context("no name")?.to_string_lossy().into_owned();
    fs::create_dir_all(&paths.removed)?;
    let dest = unused(&paths.removed, &name, |p| p.exists());
    fs::rename(paths.trash.join("files").join(stem), dest)?;
    fs::remove_file(info_file)?;
    Ok(())
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use iliada_bundle::{BundleLayout, Info, IsolationTier, Permissions};
    use iliada_types::AppId;

    #[derive(Default)]
    struct Memory(BTreeMap<String, Vec<(Key, Value)>>);

    impl Answers for Memory {
        fn take(&mut self, app: &str) -> Result<Vec<(Key, Value)>> {
            Ok(self.0.remove(app).unwrap_or_default())
        }
        fn put_back(&mut self, app: &str, answers: &[(Key, Value)]) -> Result<()> {
            if !answers.is_empty() {
                self.0.insert(app.to_owned(), answers.to_vec());
            }
            Ok(())
        }
    }

    fn paths(dir: &Path) -> Paths {
        let p = Paths {
            applications: dir.join("Applications"),
            data: dir.join("home/.local/share/iliada/apps"),
            removed: dir.join("home/.local/share/iliada/removed"),
            trash: dir.join("home/.local/share/Trash"),
            state: dir.join("home/.local/state/iliada/installed-apps.json"),
            config: dir.join("home/.config"),
        };
        fs::create_dir_all(&p.applications).unwrap();
        p
    }

    fn install(p: &Paths, id: &str, name: &str) {
        let l = BundleLayout::in_dir(&p.applications, name);
        l.create_dirs().unwrap();
        fs::write(l.executables().join("app"), "#!/bin/sh\n").unwrap();
        let info = Info {
            id: AppId::new(id).unwrap(),
            name: name.into(),
            version: "1".into(),
            executable: "app".into(),
            entry: None,
            args: vec![],
            env: Default::default(),
            icon: None,
            runtime: "iliada-base-1".into(),
            isolation: IsolationTier::Namespace,
            network: false,
            categories: vec![],
            mime_types: vec![],
            search: None,
        };
        Bundle::write_manifests(&l, &info, &Permissions::default(), None).unwrap();
    }

    fn uninstall(p: &Paths, name: &str) {
        fs::remove_dir_all(p.applications.join(format!("{name}.app"))).unwrap();
    }

    fn trash_items(p: &Paths) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(p.trash.join("files"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn data_goes_to_the_trash_with_the_app_and_comes_back_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let p = paths(dir.path());
        let mut answers = Memory::default();
        install(&p, "org.example.krita", "Krita");
        check(&p, &mut answers, false).unwrap();

        // The app saves settings and is allowed the Pictures folder.
        fs::create_dir_all(p.data.join("org.example.krita/.config")).unwrap();
        fs::write(p.data.join("org.example.krita/.config/krita.conf"), "brush=round").unwrap();
        answers.0.insert("org.example.krita".into(), vec![(Key::Camera, Value::Allow)]);

        // Removed: missing once is not enough (an update replaces it in an instant).
        uninstall(&p, "Krita");
        assert_eq!(check(&p, &mut answers, false).unwrap(), Report::default());
        assert!(p.data.join("org.example.krita").exists());
        let r = check(&p, &mut answers, false).unwrap();
        assert_eq!(r.trashed, ["Krita"]);
        assert!(!p.data.join("org.example.krita").exists());
        assert!(answers.0.is_empty(), "answers go with the data");
        assert_eq!(trash_items(&p), ["Krita data"]);
        let info = fs::read_to_string(p.trash.join("info/Krita data.trashinfo")).unwrap();
        assert!(info.contains("/iliada/removed/Krita%20data\n"), "{info}");

        // Installed again: everything comes back.
        install(&p, "org.example.krita", "Krita");
        let r = check(&p, &mut answers, false).unwrap();
        assert_eq!(r.restored, ["Krita"]);
        assert_eq!(fs::read_to_string(p.data.join("org.example.krita/.config/krita.conf")).unwrap(), "brush=round");
        assert_eq!(answers.0["org.example.krita"].len(), 1);
        assert!(trash_items(&p).is_empty());
        assert!(!p.trash.join("info/Krita data.trashinfo").exists());
        assert_eq!(fs::read_dir(&p.removed).unwrap().count(), 0);
    }

    #[test]
    fn a_removed_app_leaves_the_dock_and_opens_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let p = paths(dir.path());
        let mut answers = Memory::default();
        let dock = p.config.join("cosmic/com.system76.CosmicAppList/v1/favorites");
        let defaults = p.config.join("mimeapps.list");
        fs::create_dir_all(dock.parent().unwrap()).unwrap();
        let with = "[\n    \"com.system76.CosmicFiles\",\n    \"iliada-org.example.web\",\n    \"iliada-org.example.web2\",\n]\n";
        fs::write(&dock, with).unwrap();
        fs::write(
            &defaults,
            "[Default Applications]\nx-scheme-handler/https=iliada-org.example.web.desktop\n\
             text/html=iliada-org.example.web.desktop;iliada-org.example.web2.desktop;\nimage/png=photos.desktop\n",
        )
        .unwrap();
        install(&p, "org.example.web", "Web");
        check(&p, &mut answers, false).unwrap();
        check(&p, &mut answers, false).unwrap();
        assert_eq!(fs::read_to_string(&dock).unwrap(), with, "nothing changes while it is installed");

        uninstall(&p, "Web");
        check(&p, &mut answers, false).unwrap();
        assert_eq!(fs::read_to_string(&dock).unwrap(), with, "missing once may be an update");
        check(&p, &mut answers, false).unwrap();
        assert_eq!(
            fs::read_to_string(&dock).unwrap(),
            "[\n    \"com.system76.CosmicFiles\",\n    \"iliada-org.example.web2\",\n]\n"
        );
        assert_eq!(
            fs::read_to_string(&defaults).unwrap(),
            "[Default Applications]\ntext/html=iliada-org.example.web2.desktop\nimage/png=photos.desktop\n"
        );
    }

    #[test]
    fn the_docks_list_on_one_line() {
        assert_eq!(without_in_dock(r#"["a","iliada-b","c"]"#, "iliada-b").as_deref(), Some(r#"["a","c"]"#));
        assert_eq!(without_in_dock(r#"["a","iliada-b"]"#, "iliada-b").as_deref(), Some(r#"["a",]"#));
        assert_eq!(without_in_dock(r#"["a"]"#, "iliada-b"), None);
        assert_eq!(without_default("[Default Applications]\n", "x.desktop"), None);
    }

    #[test]
    fn an_app_that_never_ran_leaves_nothing_in_the_trash() {
        let dir = tempfile::tempdir().unwrap();
        let p = paths(dir.path());
        let mut answers = Memory::default();
        install(&p, "org.example.mines", "Mines");
        check(&p, &mut answers, false).unwrap();
        // Installed, never opened: no folder, and nothing decided yet.
        answers.0.insert("org.example.mines".into(), vec![(Key::ControlledByHomer, Value::Ask)]);
        uninstall(&p, "Mines");
        check(&p, &mut answers, false).unwrap();
        let r = check(&p, &mut answers, false).unwrap();
        assert!(r.trashed.is_empty(), "{r:?}");
        assert!(trash_items(&p).is_empty());
        assert!(answers.0.is_empty(), "the undecided answer is not kept either");
    }

    #[test]
    fn restoring_from_the_trash_by_hand_puts_it_back_once_the_app_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let p = paths(dir.path());
        let mut answers = Memory::default();
        install(&p, "org.example.gimp", "GIMP");
        check(&p, &mut answers, true).unwrap();
        fs::create_dir_all(p.data.join("org.example.gimp")).unwrap();
        uninstall(&p, "GIMP");
        check(&p, &mut answers, true).unwrap();
        check(&p, &mut answers, true).unwrap();
        assert_eq!(trash_items(&p), ["Δεδομένα GIMP"]);

        // The person restores the item (the Trash puts it at its Path).
        let original = p.removed.join("Δεδομένα GIMP");
        fs::rename(p.trash.join("files/Δεδομένα GIMP"), &original).unwrap();
        fs::remove_file(p.trash.join("info/Δεδομένα GIMP.trashinfo")).unwrap();
        check(&p, &mut answers, true).unwrap();
        assert!(original.exists(), "kept until the app is back");
        install(&p, "org.example.gimp", "GIMP");
        assert_eq!(check(&p, &mut answers, true).unwrap().restored, ["GIMP"]);
        assert!(p.data.join("org.example.gimp").is_dir());
        assert!(!original.exists());
    }

    #[test]
    fn nothing_moves_when_applications_cannot_be_trusted() {
        let dir = tempfile::tempdir().unwrap();
        let p = paths(dir.path());
        let mut answers = Memory::default();
        install(&p, "org.example.vlc", "VLC");
        check(&p, &mut answers, false).unwrap();
        fs::create_dir_all(p.data.join("org.example.vlc")).unwrap();

        // A bundle that can't be read: no one can tell what was removed.
        fs::create_dir_all(p.applications.join("Broken.app")).unwrap();
        uninstall(&p, "VLC");
        check(&p, &mut answers, false).unwrap();
        check(&p, &mut answers, false).unwrap();
        assert!(p.data.join("org.example.vlc").exists());

        // Applications can't be read at all.
        fs::remove_dir_all(&p.applications).unwrap();
        check(&p, &mut answers, false).unwrap();
        check(&p, &mut answers, false).unwrap();
        assert!(p.data.join("org.example.vlc").exists());
    }

    #[test]
    fn data_of_apps_this_service_never_saw_installed_stays() {
        let dir = tempfile::tempdir().unwrap();
        let p = paths(dir.path());
        let mut answers = Memory::default();
        fs::create_dir_all(p.data.join("org.example.other")).unwrap();
        check(&p, &mut answers, false).unwrap();
        check(&p, &mut answers, false).unwrap();
        assert!(p.data.join("org.example.other").exists());
        assert!(trash_items(&p).is_empty());
    }

    #[test]
    fn removing_an_app_again_leaves_one_item() {
        let dir = tempfile::tempdir().unwrap();
        let p = paths(dir.path());
        let mut answers = Memory::default();
        for _ in 0..2 {
            install(&p, "org.example.krita", "Krita");
            check(&p, &mut answers, false).unwrap();
            fs::create_dir_all(p.data.join("org.example.krita")).unwrap();
            uninstall(&p, "Krita");
            check(&p, &mut answers, false).unwrap();
            check(&p, &mut answers, false).unwrap();
        }
        assert_eq!(trash_items(&p), ["Krita data"], "the second install took the first item back out");
    }
}
