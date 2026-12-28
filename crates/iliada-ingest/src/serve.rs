//! Watch mode: install the apps on the app list and update them when
//! upstream changes. Users only ever see `.app` bundles; this daemon is the
//! plumbing that produces them.
//!
//! The app list (normally `/etc/iliada/apps.toml`) is *mutable state*: it is
//! re-read every tick, so an entry added by a restore or by `iliada-appd`
//! takes effect within seconds, without rebuilding the system.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};
use iliada_bundle::Bundle;
use iliada_types::AppId;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, mpsc};

use crate::elf::host_deb_arch;
use crate::pipeline::{Ingestor, Source};

/// ```toml
/// interval_secs = 21600          # how often to look for upstream updates
///
/// [[watch]]
/// debian = "gnome-calculator"    # a Debian package
///
/// [[watch]]
/// url = "https://example.org/tool_latest_amd64.deb"
///
/// [[watch]]                      # installed by hand (drag-and-drop): recorded,
/// id = "org.example.tool"        # not managed
/// name = "Tool"
/// manual = true
/// ```
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Watchlist {
    #[serde(default = "default_interval")]
    pub interval_secs: u64,
    #[serde(default = "default_concurrency")]
    pub concurrency: usize,
    #[serde(rename = "watch", default)]
    pub watches: Vec<Watch>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Watch {
    pub url: Option<String>,
    pub debian: Option<String>,
    /// App id of the installed bundle (written by iliada-appd).
    pub id: Option<String>,
    /// Display name (informational).
    pub name: Option<String>,
    /// Installed by hand; no source to install or update from.
    #[serde(default)]
    pub manual: bool,
    /// Installed from agora; `iliada-store sync` manages it.
    pub store: Option<String>,
}

fn default_interval() -> u64 {
    21600
}
fn default_concurrency() -> usize {
    2
}

impl Watchlist {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let list: Self = toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        for w in &list.watches {
            if w.url.is_some() && w.debian.is_some() {
                anyhow::bail!("a [[watch]] entry may have `url` or `debian`, not both");
            }
        }
        Ok(list)
    }
}

impl Watch {
    /// Entries we can install and update from.
    fn source(&self) -> Option<Source> {
        match (&self.url, &self.debian) {
            _ if self.manual || self.store.is_some() => None,
            (Some(u), _) => Some(Source::Url(u.clone())),
            (_, Some(d)) => Some(Source::Debian(d.clone())),
            _ => None,
        }
    }
    fn key(&self) -> String {
        match (&self.url, &self.debian) {
            (Some(u), _) => u.clone(),
            (_, Some(d)) => key_of_debian(d),
            _ => format!("id:{}", self.id.as_deref().unwrap_or_default()),
        }
    }
    /// The app id this entry installs, when it can be known in advance.
    pub fn app_id(&self, vendor_prefix: &str) -> Option<AppId> {
        if let Some(id) = &self.id {
            return AppId::new(id.clone()).ok();
        }
        self.debian.as_deref().and_then(|d| AppId::from_upstream(vendor_prefix, d).ok())
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    /// watch key → last successfully ingested fingerprint
    fingerprints: BTreeMap<String, String>,
}

/// Where each app on the list stands, for agora and the `iliada`
/// command (in the cache folder, readable by everyone).
pub const STATUS_FILE: &str = "status.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildState {
    Queued,
    Building,
    Installed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildStatus {
    pub state: BuildState,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Seconds since the Unix epoch.
    pub time: u64,
}

/// Status by app-list key ("debian:krita").
pub type Statuses = BTreeMap<String, BuildStatus>;

/// The statuses the translator last wrote into `cache_dir`.
pub fn read_status(cache_dir: &Path) -> Statuses {
    std::fs::read(cache_dir.join(STATUS_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// The key of an app from its maker's address, or of a Debian package.
pub fn key_of_debian(package: &str) -> String {
    format!("debian:{package}")
}

/// Forgets apps that are no longer on the list: asked for again, they are
/// installed again. Whether there was anything to forget.
fn forget(state: &mut State, statuses: &mut Statuses, list: &Watchlist) -> bool {
    let keys: BTreeSet<String> = list.watches.iter().map(Watch::key).collect();
    let before = state.fingerprints.len() + statuses.len();
    state.fingerprints.retain(|k, _| keys.contains(k));
    statuses.retain(|k, _| keys.contains(k));
    before != state.fingerprints.len() + statuses.len()
}

/// Whether the app of this entry is in Applications. Several entries may be
/// for one address, and only one of them knows the app's id.
fn is_there(w: &Watch, list: &Watchlist, vendor_prefix: &str, installed: &BTreeSet<String>) -> bool {
    let same = list.watches.iter().filter(|x| x.key() == w.key());
    same.filter_map(|x| x.app_id(vendor_prefix)).any(|id| installed.contains(id.as_str()))
}

async fn set_status(statuses: &Mutex<Statuses>, path: &Path, key: &str, state: BuildState, error: Option<String>) {
    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut s = statuses.lock().await;
    s.insert(key.to_owned(), BuildStatus { state, error, time });
    write_statuses(&s, path);
}

fn write_statuses(s: &Statuses, path: &Path) {
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, serde_json::to_vec_pretty(s).unwrap_or_default())
        .and_then(|_| std::fs::rename(&tmp, path))
        .is_err()
    {
        tracing::warn!("could not write the build status");
    }
}

/// Where the daemon looks for work.
#[derive(Debug, Clone)]
pub struct ServeConfig {
    pub list: PathBuf,
    pub tick: Duration,
}

enum Job {
    Watch(Watch, String),
}

/// Ids of the bundles currently installed in `dir`.
pub fn installed_ids(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "app"))
                .filter_map(|e| Bundle::open(e.path()).ok())
                .map(|b| b.info.id.to_string())
                .collect()
        })
        .unwrap_or_default()
}

pub async fn serve(ingestor: Arc<Ingestor>, cfg: ServeConfig) -> Result<()> {
    let out_dir = ingestor.config().out_dir.clone();
    let state_path = ingestor.config().cache_dir.join("watch-state.json");
    let state: State =
        std::fs::read(&state_path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let state = Arc::new(Mutex::new(state));
    let in_flight: Arc<Mutex<BTreeSet<String>>> = Arc::default();
    let status_path = ingestor.config().cache_dir.join(STATUS_FILE);
    let statuses = Arc::new(Mutex::new(read_status(&ingestor.config().cache_dir)));
    let (tx, rx) = mpsc::channel::<Job>(256);
    let rx = Arc::new(Mutex::new(rx));
    // Failed installs are tried again soon (the internet was not up yet, a
    // server hiccup), then less and less often.
    let retries: Arc<Mutex<Retries>> = Arc::default();

    let first = Watchlist::load(&cfg.list);
    // An unreadable list says nothing about what was removed.
    let mut readable = first.is_ok();
    let mut list = first.unwrap_or_else(|e| {
        tracing::warn!(error = %format!("{e:#}"), "app list unreadable; starting empty");
        Watchlist { interval_secs: default_interval(), concurrency: default_concurrency(), watches: vec![] }
    });
    for worker in 0..list.concurrency.max(1) {
        let (ing, rx, state, state_path, in_flight, statuses, status_path, retries) = (
            ingestor.clone(),
            rx.clone(),
            state.clone(),
            state_path.clone(),
            in_flight.clone(),
            statuses.clone(),
            status_path.clone(),
            retries.clone(),
        );
        tokio::spawn(async move {
            loop {
                let Some(job) = rx.lock().await.recv().await else { break };
                match job {
                    Job::Watch(watch, fp) => {
                        let Some(source) = watch.source() else { continue };
                        set_status(&statuses, &status_path, &watch.key(), BuildState::Building, None).await;
                        match ing.ingest(&source).await {
                            Ok(r) => {
                                tracing::info!(worker, bundle = %r.bundle.display(), version = %r.version, "installed");
                                let mut s = state.lock().await;
                                s.fingerprints.insert(watch.key(), fp);
                                save_state(&state_path, &s);
                                drop(s);
                                set_status(&statuses, &status_path, &watch.key(), BuildState::Installed, None).await;
                                retries.lock().await.succeeded(&watch.key());
                            }
                            Err(e) => {
                                tracing::error!(worker, source = %watch.key(), error = %format!("{e:#}"), "install failed");
                                let why = Some(format!("{e:#}"));
                                set_status(&statuses, &status_path, &watch.key(), BuildState::Failed, why).await;
                                retries.lock().await.failed(&watch.key(), Instant::now());
                            }
                        }
                        in_flight.lock().await.remove(&watch.key());
                    }
                }
            }
        });
    }

    let mut list_mtime = mtime(&cfg.list);
    let mut next_update_check = Instant::now();
    tracing::info!(list = %cfg.list.display(), "watching");
    loop {
        // 1. The app list changed (an app was added by a restore, by hand, or by appd).
        let m = mtime(&cfg.list);
        let list_changed = m != list_mtime;
        if list_changed {
            list_mtime = m;
            match Watchlist::load(&cfg.list) {
                Ok(l) => {
                    list = l;
                    readable = true;
                }
                Err(e) => tracing::warn!(error = %format!("{e:#}"), "app list unreadable; keeping the previous one"),
            }
        }

        if readable {
            let (mut state, mut statuses) = (state.lock().await, statuses.lock().await);
            if forget(&mut state, &mut statuses, &list) {
                save_state(&state_path, &state);
                write_statuses(&statuses, &status_path);
            }
        }

        // 2. New entries now; upstream updates every interval_secs.
        let full_check = Instant::now() >= next_update_check;
        if full_check {
            ingestor.invalidate_indexes().await;
            // Which apps Debian has, for agora and the iliada command.
            let ing = ingestor.clone();
            tokio::spawn(async move {
                let c = ing.config();
                let arch = c.arch.clone().unwrap_or_else(|| host_deb_arch().to_owned());
                if let Err(e) = crate::appstream::refresh(ing.fetcher(), &c.cache_dir, &c.mirror, &c.suite, &arch).await
                {
                    tracing::warn!(error = %format!("{e:#}"), "could not get Debian's app list");
                }
            });
            next_update_check = Instant::now() + Duration::from_secs(list.interval_secs.max(60));
        }
        let retry_due = retries.lock().await.take_due(Instant::now());
        if full_check || list_changed || retry_due {
            let installed = installed_ids(&out_dir);
            for w in list.watches.iter().filter(|w| w.source().is_some()) {
                let known = state.lock().await.fingerprints.get(&w.key()).cloned();
                if known.is_some() && !full_check {
                    continue;
                }
                let present = is_there(w, &list, &ingestor.config().vendor_prefix, &installed);
                // Installed once and removed since: an update must not bring
                // it back.
                if known.is_some() && !present {
                    continue;
                }
                let fp = match fingerprint(&ingestor, w).await {
                    Ok(fp) => fp,
                    Err(e) => {
                        tracing::warn!(source = %w.key(), error = %format!("{e:#}"), "cannot check source");
                        if known.is_none() {
                            let why = Some(format!("{e:#}"));
                            set_status(&statuses, &status_path, &w.key(), BuildState::Failed, why).await;
                            retries.lock().await.failed(&w.key(), Instant::now());
                        }
                        continue;
                    }
                };
                if known.as_deref() == Some(fp.as_str()) {
                    continue;
                }
                // Already installed (e.g. recorded by iliada-appd): adopt it
                // instead of reinstalling; update only when upstream changes.
                if known.is_none() && present {
                    let mut s = state.lock().await;
                    s.fingerprints.insert(w.key(), fp);
                    save_state(&state_path, &s);
                    continue;
                }
                if in_flight.lock().await.insert(w.key()) {
                    tracing::info!(source = %w.key(), "queueing install/update");
                    set_status(&statuses, &status_path, &w.key(), BuildState::Queued, None).await;
                    tx.send(Job::Watch(w.clone(), fp)).await?;
                }
            }
        }

        // 3. Idle: no need to keep the package index in memory until the
        // next check.
        if in_flight.lock().await.is_empty() {
            ingestor.release_indexes().await;
        }

        tokio::select! {
            _ = tokio::time::sleep(cfg.tick) => {}
            _ = tokio::signal::ctrl_c() => { tracing::info!("shutting down"); return Ok(()); }
        }
    }
}

/// When to try failed installs again: after a minute, then twice as long
/// each time, up to an hour.
#[derive(Debug, Default)]
struct Retries(BTreeMap<String, (Instant, u32)>);

impl Retries {
    fn failed(&mut self, key: &str, now: Instant) {
        let tries = self.0.get(key).map_or(0, |&(_, n)| n);
        let wait = Duration::from_secs(60 << tries.min(6)).min(Duration::from_secs(3600));
        self.0.insert(key.to_owned(), (now + wait, tries + 1));
    }

    fn succeeded(&mut self, key: &str) {
        self.0.remove(key);
    }

    /// Whether a try is due. Due ones wait again until that try ends
    /// (its failure sets the next time).
    fn take_due(&mut self, now: Instant) -> bool {
        let mut due = false;
        for (when, _) in self.0.values_mut() {
            if *when <= now {
                *when = now + Duration::from_secs(3600);
                due = true;
            }
        }
        due
    }
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn save_state(path: &Path, s: &State) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(path, serde_json::to_vec_pretty(s).unwrap_or_default()) {
        tracing::warn!(error = %e, "could not persist watch state");
    }
}

async fn fingerprint(ing: &Ingestor, w: &Watch) -> Result<String> {
    match (&w.url, &w.debian) {
        (Some(url), _) => Ok(ing.fetcher().validator(url).await?.unwrap_or_else(|| "unversioned".into())),
        (_, Some(pkg)) => {
            let arch = ing.config().arch.clone().unwrap_or_else(|| host_deb_arch().to_owned());
            let idx = ing.index(&arch).await?;
            let e = idx.get(pkg).with_context(|| format!("{pkg} not in index"))?;
            Ok(format!("{}@{}", e.version, e.sha256))
        }
        _ => anyhow::bail!("entry has no source"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removed_app_is_forgotten_and_not_updated() {
        let url = "https://example.org/browser.deb";
        let list = |t: &str| toml::from_str::<Watchlist>(t).unwrap();
        let twice = list(&format!(
            "[[watch]]\nurl = \"{url}\"\n[[watch]]\nurl = \"{url}\"\nid = \"org.debian.browser\"\n\
             [[watch]]\ndebian = \"jq\"\n"
        ));
        let has = |ids: &[&str]| ids.iter().map(|i| (*i).to_owned()).collect::<BTreeSet<_>>();
        // Either entry finds the app; a Debian package needs no id.
        for w in &twice.watches[..2] {
            assert!(is_there(w, &twice, "org.debian", &has(&["org.debian.browser"])));
            assert!(!is_there(w, &twice, "org.debian", &has(&["org.debian.jq"])));
        }
        assert!(is_there(&twice.watches[2], &twice, "org.debian", &has(&["org.debian.jq"])));
        // What an earlier version left behind: nothing says it is there.
        let left = list(&format!("[[watch]]\nurl = \"{url}\"\n"));
        assert!(!is_there(&left.watches[0], &left, "org.debian", &has(&["org.debian.jq"])));

        let done = |key: &str| (key.to_owned(), BuildStatus { state: BuildState::Installed, error: None, time: 1 });
        let mut state = State::default();
        state.fingerprints.insert(url.into(), "1".into());
        state.fingerprints.insert(key_of_debian("jq"), "1".into());
        let mut statuses: Statuses = [done(url), done("debian:jq")].into();
        assert!(!forget(&mut state, &mut statuses, &twice), "all are on the list");
        assert!(forget(&mut state, &mut statuses, &left));
        assert_eq!(state.fingerprints.keys().collect::<Vec<_>>(), [url]);
        assert_eq!(statuses.keys().collect::<Vec<_>>(), [url]);
    }

    #[test]
    fn failed_installs_are_tried_again_less_and_less_often() {
        let t0 = Instant::now();
        let mut r = Retries::default();
        assert!(!r.take_due(t0));
        r.failed("chrome", t0);
        assert!(!r.take_due(t0 + Duration::from_secs(59)));
        assert!(r.take_due(t0 + Duration::from_secs(60)));
        // Not again while that try runs.
        assert!(!r.take_due(t0 + Duration::from_secs(61)));
        r.failed("chrome", t0 + Duration::from_secs(70));
        assert!(!r.take_due(t0 + Duration::from_secs(70 + 119)));
        assert!(r.take_due(t0 + Duration::from_secs(70 + 120)));
        for _ in 0..20 {
            r.failed("chrome", t0);
        }
        assert!(!r.take_due(t0 + Duration::from_secs(3599)));
        assert!(r.take_due(t0 + Duration::from_secs(3600)));
        r.succeeded("chrome");
        assert!(!r.take_due(t0 + Duration::from_secs(99_999)));
    }

    #[test]
    fn parses_managed_and_manual_entries() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("apps.toml");
        std::fs::write(
            &p,
            "# my apps\n[[watch]]\ndebian = \"jq\"\n\n[[watch]]\nid = \"org.example.tool\"\nname = \"Tool\"\nmanual = true\n",
        )
        .unwrap();
        let l = Watchlist::load(&p).unwrap();
        assert_eq!(l.interval_secs, 21600);
        assert!(l.watches[0].source().is_some());
        assert_eq!(l.watches[0].app_id("org.debian").unwrap().as_str(), "org.debian.jq");
        assert!(l.watches[1].source().is_none(), "manual entries are recorded, not managed");
        std::fs::write(&p, "[[watch]]\ndebian = \"a\"\nurl = \"https://x\"\n").unwrap();
        assert!(Watchlist::load(&p).is_err());
    }
}
