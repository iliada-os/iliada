//! `iliada-searchd`: the search service (one per person, started with the
//! session). It indexes the home folder, keeps the index current, and
//! answers the overlay on `$XDG_RUNTIME_DIR/iliada-searchd.sock`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};
use iliada_search::clipboard::Store;
use iliada_search::extensions::{self, Outcome};
use iliada_search::files::{FileIndex, skipped};
use iliada_search::proto::{Request, Response, socket_path};
use iliada_search::usage::Usage;
use iliada_search::windows::{self, Focus};
use iliada_search::{Engine, actions, agora, apps};
use notify::{EventKind, RecursiveMode, Watcher};

const BUNDLES: [&str; 1] = ["/Applications"];

fn bundle_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = BUNDLES.iter().map(PathBuf::from).collect();
    v.extend(iliada_search::home().map(|h| h.join("Applications")));
    v
}

fn load_apps() -> Vec<apps::App> {
    apps::load(&apps::entry_dirs(), &bundle_dirs())
}

/// When the newest change to any app folder was (to reload apps then).
fn apps_changed() -> Option<SystemTime> {
    apps::entry_dirs().iter().chain(bundle_dirs().iter()).filter_map(|d| d.metadata().ok()?.modified().ok()).max()
}

/// When Search extensions last changed: installed or removed, or turned
/// off or given another keyword in Settings.
fn extensions_changed() -> (Option<SystemTime>, Option<SystemTime>) {
    let modified = |p: &Path| p.metadata().ok()?.modified().ok();
    let choices = iliada_bundle::search::Choices::default_path();
    (modified(Path::new(BUNDLES[0])), choices.as_deref().and_then(modified))
}

fn load_extensions(engine: &Engine, host: &extensions::Host) {
    let found = iliada_bundle::search::installed();
    let active: Vec<&str> = found.iter().filter(|e| e.active()).map(|e| e.id.as_str()).collect();
    host.stop_idle(&active);
    if !found.is_empty() {
        tracing::info!(extensions = found.len(), active = active.len(), "Search extensions");
    }
    *engine.extensions.write().unwrap_or_else(|e| e.into_inner()) = found;
}

/// An app in the Trash is not left running without its files and its icon.
/// Its windows are asked to close, so it can still offer to save.
fn close_windows_of(engine: &Engine, focus: &Focus, ids: &[String]) {
    let open = engine.windows.read().unwrap_or_else(|e| e.into_inner()).clone();
    for w in open.iter().filter(|w| ids.iter().any(|id| id.eq_ignore_ascii_case(&w.app_id))) {
        if let Err(e) = focus.close(&w.identifier) {
            tracing::warn!("closing a window of {}: {e:#}", w.app_id);
        }
    }
}

fn clip(store: &Mutex<Store>) -> std::sync::MutexGuard<'_, Store> {
    store.lock().unwrap_or_else(|e| e.into_inner())
}

fn serve(
    engine: Arc<Engine>,
    store: Arc<Mutex<Store>>,
    focus: Arc<Focus>,
    host: Arc<extensions::Host>,
    stream: UnixStream,
) {
    let Ok(read) = stream.try_clone() else { return };
    let mut writer = stream;
    for line in BufReader::new(read).lines() {
        let Ok(line) = line else { return };
        let reply = match serde_json::from_str::<Request>(&line) {
            Ok(Request::Search { query, homer, limit }) => match engine.route(&query) {
                // An extension answers; the overlay asks it separately.
                Some((ext, rest)) => Response::Extension {
                    extension: ext.id,
                    title: ext.title,
                    keyword: ext.keyword,
                    placeholder: ext.placeholder,
                    query: rest,
                },
                None => {
                    let t = Instant::now();
                    let hits = engine.search(&query, homer, limit);
                    Response::Hits { hits, micros: t.elapsed().as_micros() as u64 }
                }
            },
            Ok(Request::OpenWith { path }) => {
                let t = Instant::now();
                let mut hits = engine.open_with(&path);
                hits.extend(actions::extras(&iliada_search::engine::file_hit(&path, path.is_dir())));
                Response::Hits { hits, micros: t.elapsed().as_micros() as u64 }
            }
            Ok(Request::Used { hit }) => {
                engine.used(&hit);
                Response::Done
            }
            Ok(Request::Forget) => {
                let mut u = engine.usage.lock().unwrap_or_else(|e| e.into_inner());
                u.forget();
                let _ = u.save();
                Response::Done
            }
            Ok(Request::Stats) => {
                let f = engine.files.read().unwrap_or_else(|e| e.into_inner());
                Response::Stats {
                    files: f.len() - f.removed(),
                    removed: f.removed(),
                    apps: engine.apps.read().map_or(0, |a| a.len()),
                    offers: engine.offers.read().map_or(0, |o| o.len()),
                    memory: f.memory(),
                    indexing: engine.indexing.load(Ordering::Relaxed),
                }
            }
            Ok(Request::Clipboard { query, limit }) => {
                let t = Instant::now();
                let hits = clip(&store).search(&query, limit);
                Response::Hits { hits, micros: t.elapsed().as_micros() as u64 }
            }
            Ok(Request::ClipboardExtras { id }) => {
                let t = Instant::now();
                let hits = clip(&store).extras(id);
                Response::Hits { hits, micros: t.elapsed().as_micros() as u64 }
            }
            Ok(Request::ClipboardPin { id, pinned }) => {
                if clip(&store).pin(id, pinned) {
                    Response::Done
                } else {
                    Response::Error { message: "that copy is no longer in the history".into() }
                }
            }
            Ok(Request::ClipboardDelete { id }) => {
                if clip(&store).delete(id) {
                    Response::Done
                } else {
                    Response::Error { message: "that copy is no longer in the history".into() }
                }
            }
            Ok(Request::ClipboardClear) => {
                clip(&store).clear();
                Response::Done
            }
            Ok(Request::ClipboardRestore { id }) => {
                let guard = clip(&store);
                match guard.get(id).cloned() {
                    Some(item) => {
                        let blob = guard.blob(&item);
                        drop(guard);
                        match iliada_search::clipboard::restore(&item, blob.as_deref()) {
                            Ok(()) => Response::Done,
                            Err(e) => Response::Error { message: format!("{e:#}") },
                        }
                    }
                    None => Response::Error { message: "that copy is no longer in the history".into() },
                }
            }
            Ok(Request::ClipboardSetEnabled { enabled }) => match clip(&store).set_enabled(enabled) {
                Ok(()) => Response::Done,
                Err(e) => Response::Error { message: format!("{e:#}") },
            },
            Ok(Request::ClipboardExclude { app, exclude }) => match clip(&store).set_excluded(&app, exclude) {
                Ok(()) => Response::Done,
                Err(e) => Response::Error { message: format!("{e:#}") },
            },
            Ok(Request::ClipboardConfig) => {
                let mut s = clip(&store);
                s.reload_config();
                let c = s.config().clone();
                Response::ClipboardConfig { enabled: c.enabled, exclude: c.exclude }
            }
            Ok(Request::PreviewPath { path }) => Response::Preview { preview: iliada_search::preview::for_path(&path) },
            Ok(Request::PreviewClipboard { id }) => {
                let guard = clip(&store);
                match guard.get(id).cloned() {
                    Some(item) => {
                        let blob = guard.blob(&item);
                        drop(guard);
                        let image_out = iliada_search::runtime_dir()
                            .or_else(iliada_search::cache_dir)
                            .map(|d| d.join("quicklook").join(format!("clip-{id}")));
                        if let Some(p) = image_out.as_deref()
                            && let Some(parent) = p.parent()
                        {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        Response::Preview {
                            preview: iliada_search::preview::for_clipboard(
                                &item,
                                blob.as_deref(),
                                image_out.as_deref(),
                            ),
                        }
                    }
                    None => Response::Error { message: "that copy is no longer in the history".into() },
                }
            }
            Ok(Request::ExtensionQuery { extension, query }) => {
                let t = Instant::now();
                let ext = engine
                    .extensions
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .iter()
                    .find(|e| e.id == extension && e.active())
                    .cloned();
                match ext {
                    // Only what follows the keyword, and only when something does.
                    Some(ext) if !query.trim().is_empty() => match host.query(&ext, query.trim()) {
                        Outcome::Results(hits) => Response::Hits { hits, micros: t.elapsed().as_micros() as u64 },
                        Outcome::NoResults => {
                            Response::Hits { hits: Vec::new(), micros: t.elapsed().as_micros() as u64 }
                        }
                        Outcome::Stale => Response::Stale,
                    },
                    Some(_) => Response::Hits { hits: Vec::new(), micros: 0 },
                    None => Response::Error { message: "that Search extension is not on".into() },
                }
            }
            Ok(Request::ExtensionsStop) => {
                host.stop_all();
                Response::Done
            }
            Ok(Request::FocusWindow { identifier }) => match focus.focus(&identifier) {
                Ok(()) => Response::Done,
                Err(e) => {
                    tracing::warn!("switching to a window: {e:#}");
                    Response::Error { message: format!("{e:#}") }
                }
            },
            Ok(Request::CloseWindow { identifier }) => match focus.close(&identifier) {
                Ok(()) => Response::Done,
                Err(e) => Response::Error { message: format!("{e:#}") },
            },
            Ok(Request::ChangeWindow { identifier, change }) => match focus.change(&identifier, change) {
                Ok(()) => Response::Done,
                Err(e) => Response::Error { message: format!("{e:#}") },
            },
            Ok(Request::Windows) => match focus.now() {
                Ok((front, windows)) => Response::Windows { front, windows },
                Err(e) => Response::Error { message: format!("{e:#}") },
            },
            Ok(Request::ShowWindows { enabled }) => {
                engine.show_windows.store(enabled, Ordering::Relaxed);
                match windows::Config::default_path() {
                    Some(path) => {
                        let mut cfg = windows::Config::load(&path);
                        cfg.windows = enabled;
                        match cfg.save(&path) {
                            Ok(()) => Response::Done,
                            Err(e) => Response::Error { message: format!("{e:#}") },
                        }
                    }
                    None => Response::Error { message: "HOME is not set".into() },
                }
            }
            Err(e) => Response::Error { message: format!("bad request: {e}") },
        };
        let Ok(mut out) = serde_json::to_vec(&reply) else { return };
        out.push(b'\n');
        if writer.write_all(&out).is_err() {
            return;
        }
    }
}

/// Index the home folder (again), and swap the new index in.
fn reindex(engine: &Engine, home: &Path) {
    engine.indexing.store(true, Ordering::Relaxed);
    let t = Instant::now();
    let index = FileIndex::build(home);
    tracing::info!(
        entries = index.len(),
        ms = t.elapsed().as_millis() as u64,
        mb = index.memory() / 1_000_000,
        "indexed the home folder"
    );
    *engine.files.write().unwrap_or_else(|e| e.into_inner()) = index;
    engine.indexing.store(false, Ordering::Relaxed);
}

/// Whether a changed path is one the index leaves out (hidden, or in a
/// hidden or skipped folder).
fn left_out(home: &Path, path: &Path) -> bool {
    path.strip_prefix(home).map_or(true, |rel| rel.components().any(|c| skipped(&c.as_os_str().to_string_lossy())))
}

/// Follow changes to the home folder. Returns when watching fails (too
/// many folders for inotify): the periodic re-index covers it then.
///
/// Only the folders the index covers are watched, one by one: hidden ones
/// (a browser's cache makes and deletes folders all the time) would cost
/// work and disk writes for nothing.
fn watch(engine: Arc<Engine>, home: PathBuf) -> Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut watcher = notify::recommended_watcher(tx)?;
    let n = watch_tree(&mut watcher, &home).context("watching the home folder")?;
    tracing::info!(folders = n, "following changes to the home folder");
    for event in rx {
        let Ok(event) = event else { continue };
        let paths: Vec<_> = event.paths.iter().filter(|p| !left_out(&home, p)).cloned().collect();
        if paths.is_empty() {
            continue;
        }
        use notify::event::{ModifyKind, RenameMode};
        // New folders (made or moved in) are watched too.
        if matches!(event.kind, EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_))) {
            for p in paths.iter().filter(|p| p.is_dir() && !p.is_symlink()) {
                watch_tree(&mut watcher, p).context("watching a new folder")?;
            }
        }
        let mut files = engine.files.write().unwrap_or_else(|e| e.into_inner());
        match event.kind {
            EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(RenameMode::To)) => {
                for p in &paths {
                    add(&mut files, p);
                }
            }
            EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
                for p in &paths {
                    files.remove(p);
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)) if paths.len() == 2 => {
                files.remove(&paths[0]);
                add(&mut files, &paths[1]);
            }
            EventKind::Modify(ModifyKind::Name(_)) => {
                for p in &paths {
                    if p.exists() {
                        add(&mut files, p);
                    } else {
                        files.remove(p);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Watches `dir` and every folder in it that the index covers. Returns how
/// many folders that is.
fn watch_tree(watcher: &mut impl Watcher, dir: &Path) -> Result<usize> {
    let mut todo = vec![dir.to_path_buf()];
    let mut n = 0;
    while let Some(d) = todo.pop() {
        match watcher.watch(&d, RecursiveMode::NonRecursive) {
            Ok(()) => n += 1,
            // Gone already (a folder made and deleted at once).
            Err(e)
                if matches!(&e.kind, notify::ErrorKind::PathNotFound)
                    || matches!(&e.kind, notify::ErrorKind::Io(io) if io.kind() == std::io::ErrorKind::NotFound) =>
            {
                continue;
            }
            Err(e) => return Err(e.into()),
        }
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) && !skipped(&e.file_name().to_string_lossy()) {
                todo.push(e.path());
            }
        }
    }
    Ok(n)
}

fn add(files: &mut FileIndex, p: &Path) {
    let dir = p.is_dir();
    files.insert(p, dir);
    // A folder moved in brings what is in it.
    if dir && std::fs::read_dir(p).is_ok_and(|mut r| r.next().is_some()) {
        files.add_tree(p);
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        // notify reports folders deleted under it at info level: not worth
        // a line in the journal each time.
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,notify=warn".into()),
        )
        .init();
    let home = iliada_search::home().context("HOME is not set")?;
    let sock = socket_path().context("XDG_RUNTIME_DIR is not set")?;

    let offers_cache = agora::cache_path();
    let engine = Arc::new(Engine::new(
        FileIndex::new(&home),
        load_apps(),
        offers_cache.as_deref().map(agora::load_cache).unwrap_or_default(),
        Usage::default_path().as_deref().map(Usage::load).unwrap_or_default(),
        iliada_search::recent::default_path(),
    ));
    *engine.installed.write().unwrap_or_else(|e| e.into_inner()) = agora::installed(&bundle_dirs());
    let show_windows =
        windows::Config::default_path().as_deref().map(windows::Config::load).unwrap_or_default().windows;
    engine.show_windows.store(show_windows, Ordering::Relaxed);

    let store = match Store::default_paths() {
        Some((dir, cfg)) => match Store::open(dir, cfg) {
            Ok(s) => Arc::new(Mutex::new(s)),
            Err(e) => {
                tracing::warn!("clipboard history unavailable: {e:#}");
                let tmp = std::env::temp_dir().join(format!("iliada-clipboard-{}", std::process::id()));
                Arc::new(Mutex::new(Store::open(tmp, PathBuf::from("/dev/null")).expect("temp clipboard store")))
            }
        },
        None => {
            let tmp = std::env::temp_dir().join(format!("iliada-clipboard-{}", std::process::id()));
            Arc::new(Mutex::new(Store::open(tmp, PathBuf::from("/dev/null")).expect("temp clipboard store")))
        }
    };
    {
        let store = store.clone();
        // Started before the desktop (no display yet), or after the display
        // went away: try again, rather than never keeping history.
        std::thread::spawn(move || {
            let mut warned = false;
            loop {
                if let Err(e) = iliada_search::clipboard_watch::watch(store.clone())
                    && !warned
                {
                    tracing::warn!("not watching the clipboard yet (trying again): {e:#}");
                    warned = true;
                }
                std::thread::sleep(std::time::Duration::from_secs(5));
            }
        });
    }

    // Open windows: follow the compositor's list, to switch to one.
    let focus = Arc::new(Focus::default());
    {
        let (engine, focus) = (engine.clone(), focus.clone());
        std::thread::spawn(move || windows::keep_watching(engine, focus));
    }

    // Search extensions: started in their sandbox when their keyword is
    // typed, stopped when the overlay closes or after a while unused.
    let host = Arc::new(extensions::Host::new());
    load_extensions(&engine, &host);
    {
        let (engine, host) = (engine.clone(), host.clone());
        std::thread::spawn(move || {
            let mut seen = extensions_changed();
            loop {
                std::thread::sleep(Duration::from_secs(5));
                let now = extensions_changed();
                if now != seen {
                    seen = now;
                    load_extensions(&engine, &host);
                } else {
                    let ext = engine.extensions.read().unwrap_or_else(|e| e.into_inner());
                    let active: Vec<&str> = ext.iter().filter(|e| e.active()).map(|e| e.id.as_str()).collect();
                    host.stop_idle(&active);
                }
            }
        });
    }

    // Answer at once (apps, Settings and answers work while the home folder
    // is indexed).
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).with_context(|| format!("listening on {}", sock.display()))?;

    // Files: index, then follow changes; index again every few hours, or
    // sooner when many entries were removed.
    {
        let (engine, home) = (engine.clone(), home.clone());
        std::thread::spawn(move || {
            reindex(&engine, &home);
            let watcher = {
                let (engine, home) = (engine.clone(), home.clone());
                std::thread::spawn(move || {
                    if let Err(e) = watch(engine, home) {
                        tracing::warn!("not following changes to the home folder: {e:#}");
                    }
                })
            };
            let mut last = Instant::now();
            loop {
                std::thread::sleep(Duration::from_secs(600));
                let (len, removed) = {
                    let f = engine.files.read().unwrap_or_else(|e| e.into_inner());
                    (f.len(), f.removed())
                };
                let stale = removed * 4 > len;
                let unwatched = watcher.is_finished() && last.elapsed() > Duration::from_secs(1800);
                if stale || unwatched || last.elapsed() > Duration::from_secs(6 * 3600) {
                    reindex(&engine, &home);
                    last = Instant::now();
                }
            }
        });
    }
    // Apps: reload when an app folder changes (an app installed or removed).
    {
        let (engine, focus) = (engine.clone(), focus.clone());
        std::thread::spawn(move || {
            let mut seen = apps_changed();
            let mut bundles = apps::bundles(&bundle_dirs());
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let now = apps_changed();
                if now != seen {
                    seen = now;
                    let trash = iliada_bundle::trash::home_trash().map(|t| t.join("files"));
                    let there = apps::bundles(&bundle_dirs());
                    close_windows_of(&engine, &focus, &apps::trashed(&bundles, &there, trash.as_deref()));
                    bundles = there;
                    *engine.apps.write().unwrap_or_else(|e| e.into_inner()) = load_apps();
                    *engine.installed.write().unwrap_or_else(|e| e.into_inner()) = agora::installed(&bundle_dirs());
                    tracing::info!("apps reloaded");
                }
            }
        });
    }
    // People: read again when Contacts changes. After a failure it waits for
    // the next change.
    {
        let engine = engine.clone();
        std::thread::spawn(move || {
            let mut seen = None;
            loop {
                let now = iliada_search::people::changed();
                if now != seen {
                    seen = now;
                    match iliada_search::people::load() {
                        Ok(all) => *engine.people.write().unwrap_or_else(|e| e.into_inner()) = all,
                        Err(e) => tracing::warn!("contacts: {e:#}"),
                    }
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }
    // Exchange rates: the ones kept, then today's, then every six hours
    // (the ECB publishes once each working day).
    {
        let engine = engine.clone();
        let cache = iliada_search::currency::cache_path();
        if let Some(kept) = cache.as_deref().and_then(iliada_search::currency::load) {
            *engine.rates.write().unwrap_or_else(|e| e.into_inner()) = Some(kept);
        }
        std::thread::spawn(move || {
            loop {
                match iliada_search::currency::fetch() {
                    Ok(rates) => {
                        if let Some(c) = &cache {
                            iliada_search::currency::save(c, &rates);
                        }
                        tracing::info!(date = %rates.date, "exchange rates");
                        *engine.rates.write().unwrap_or_else(|e| e.into_inner()) = Some(rates);
                    }
                    Err(e) => tracing::warn!("exchange rates: {e:#}"),
                }
                std::thread::sleep(Duration::from_secs(6 * 3600));
            }
        });
    }
    // agora: at start, then every six hours.
    {
        let engine = engine.clone();
        std::thread::spawn(move || {
            loop {
                match agora::fetch() {
                    Ok(offers) => {
                        if let Some(c) = &offers_cache {
                            agora::save_cache(c, &offers);
                        }
                        tracing::info!(apps = offers.len(), "agora catalogue");
                        *engine.offers.write().unwrap_or_else(|e| e.into_inner()) = offers;
                    }
                    Err(e) => tracing::warn!("agora catalogue: {e:#}"),
                }
                std::thread::sleep(Duration::from_secs(6 * 3600));
            }
        });
    }

    tracing::info!(socket = %sock.display(), "ready");
    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                let (engine, store, focus, host) = (engine.clone(), store.clone(), focus.clone(), host.clone());
                std::thread::spawn(move || serve(engine, store, focus, host, s));
            }
            Err(e) => tracing::warn!("accept: {e}"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_folders_search_covers_are_watched() {
        let t = tempfile::tempdir().unwrap();
        for d in ["Documents/Work", "Music", ".cache/browser/a", "Code/node_modules/x", "Code/.git/objects"] {
            std::fs::create_dir_all(t.path().join(d)).unwrap();
        }
        std::fs::write(t.path().join("Documents/notes.txt"), "").unwrap();
        let mut w = notify::recommended_watcher(|_| {}).unwrap();
        // The home, Documents, Documents/Work, Music and Code.
        assert_eq!(watch_tree(&mut w, t.path()).unwrap(), 5);
        // A folder that is gone already is skipped.
        assert_eq!(watch_tree(&mut w, &t.path().join("gone")).unwrap(), 0);
    }
}
