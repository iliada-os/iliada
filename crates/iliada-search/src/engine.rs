//! Putting the sources together: one ranked list per keystroke.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use iliada_types::text::{bare, plain};
use iliada_types::web::SearchEngine;

use crate::agora::Offer;
use crate::apps::App;
use crate::extensions::Extension;
use crate::files::FileIndex;
use crate::people::Person;
use crate::settings::{ACTIONS, PAGES};
use crate::usage::Usage;
use crate::windows::{Window, listable};
use crate::{Action, Hit, Icon, Kind, actions, calc};

/// Everything the search knows. Each part is swapped or updated on its
/// own (the file index while the home folder is walked, apps when one is
/// installed), behind its own lock.
#[derive(Debug)]
pub struct Engine {
    pub files: RwLock<FileIndex>,
    pub apps: RwLock<Vec<App>>,
    pub offers: RwLock<Vec<Offer>>,
    /// Installed bundle names, lower-case (offers for these are hidden).
    pub installed: RwLock<HashSet<String>>,
    pub usage: Mutex<Usage>,
    pub recent: Option<PathBuf>,
    /// The home folder is being indexed (results may be missing files).
    pub indexing: std::sync::atomic::AtomicBool,
    /// Open windows, in the compositor's order (kept current by
    /// [`crate::windows::watch`]).
    pub windows: RwLock<Vec<Window>>,
    /// Settings → Privacy → Search: show open windows.
    pub show_windows: std::sync::atomic::AtomicBool,
    /// Installed Search extensions (on or off, with their keywords).
    pub extensions: RwLock<Vec<Extension>>,
    /// Everyone in Contacts.
    pub people: RwLock<Vec<Person>>,
    /// Today's exchange rates, once fetched ("100 usd in eur").
    pub rates: RwLock<Option<crate::currency::Rates>>,
}

/// Rows of each kind, at most.
const FILES: usize = 12;
const WINDOWS: usize = 8;
const PEOPLE: usize = 5;

/// An open window comes before its app's "open a new window" row when it
/// matches about as well.
const WINDOW_LEAD: i64 = 60;

/// Words that make a query a question or a request for Homer: his row
/// then comes first.
const HOMER_FIRST: [&str; 16] = [
    "remind me",
    "note ",
    "note:",
    "todo ",
    "todo:",
    "how ",
    "what ",
    "why ",
    "when ",
    "where ",
    "who ",
    "can you",
    "please ",
    "help me",
    "explain ",
    "summarize ",
];

/// Folders (as a path's start) shown first in their own folder listing.
fn file_icon(path: &Path, dir: bool) -> Icon {
    if dir {
        return Icon::Name("folder".into());
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" | "bmp" | "tif" | "tiff" => "image-x-generic",
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" => "audio-x-generic",
        "mp4" | "mkv" | "webm" | "mov" | "avi" => "video-x-generic",
        "pdf" => "application-pdf",
        "doc" | "docx" | "odt" | "rtf" => "x-office-document",
        "xls" | "xlsx" | "ods" | "csv" => "x-office-spreadsheet",
        "ppt" | "pptx" | "odp" => "x-office-presentation",
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" | "deb" => "package-x-generic",
        "rs" | "py" | "js" | "ts" | "c" | "h" | "cpp" | "go" | "java" | "nix" | "sh" | "toml" | "json" | "html"
        | "css" => "text-x-script",
        "app" => "application-x-executable",
        _ => "text-x-generic",
    };
    Icon::Name(name.into())
}

/// Apps that are open once at most: opening one brings its window forward,
/// so an ordinary search shows the app alone, not its window as well.
const OPEN_ONCE: &[&str] =
    &["org.iliada.Assistant", "org.iliada.Agora", "org.iliada.Contacts", "org.iliada.Calendar", "org.iliada.Setup"];

/// The app a window belongs to: its desktop entry's id is the window's
/// app id, or ends with it (`firefox` → `org.mozilla.firefox`), or the
/// other way round.
fn app_for<'a>(apps: &'a [App], app_id: &str) -> Option<&'a App> {
    let want = app_id.trim_end_matches(".desktop");
    if want.is_empty() {
        return None;
    }
    apps.iter()
        .find(|a| a.id.eq_ignore_ascii_case(want))
        .or_else(|| apps.iter().find(|a| last_part(&a.id).eq_ignore_ascii_case(want)))
        .or_else(|| apps.iter().find(|a| a.id.eq_ignore_ascii_case(last_part(want))))
}

/// `org.mozilla.firefox` → `firefox`.
fn last_part(id: &str) -> &str {
    id.rsplit('.').next().unwrap_or(id)
}

/// A result for an open window: its title, its app's name and icon.
pub fn window_hit(w: &Window, app: Option<&App>) -> Hit {
    let name = app.map_or_else(|| w.app_id.clone(), |a| a.shown_name().to_owned());
    let title = if w.title.trim().is_empty() { name.clone() } else { w.title.clone() };
    let icon = app.and_then(|a| a.icon.clone()).unwrap_or_else(|| {
        Icon::Name(if w.app_id.is_empty() { "application-x-executable".into() } else { w.app_id.clone() })
    });
    let mut h = Hit::new(Kind::Window, title, Action::FocusWindow { identifier: w.identifier.clone() }).subtitle(name);
    h.icon = Some(icon);
    h
}

/// A result for a file or folder.
pub fn file_hit(path: &Path, dir: bool) -> Hit {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
    let parent = path.parent().map(crate::tilde).unwrap_or_default();
    Hit {
        kind: if dir { Kind::Folder } else { Kind::File },
        title: name,
        subtitle: parent,
        icon: Some(file_icon(path, dir)),
        action: Action::Open(path.to_owned()),
        key: format!("file:{}", path.display()),
        score: 0,
        clip_id: 0,
        pinned: false,
        at: 0,
        source: String::new(),
        also: Vec::new(),
    }
}

struct Fuzzy {
    matcher: Matcher,
    pattern: Pattern,
    buf: Vec<char>,
    /// Names with a letter left out count too ("setings").
    scattered: bool,
}

impl Fuzzy {
    fn new(q: &str) -> Self {
        Fuzzy {
            matcher: Matcher::new(Config::DEFAULT),
            pattern: Pattern::new(&unaccented(q), CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy),
            buf: Vec::new(),
            scattered: true,
        }
    }
    fn score(&mut self, text: &str) -> Option<i64> {
        self.pattern.score(Utf32Str::new(&unaccented(text), &mut self.buf), &mut self.matcher).map(i64::from)
    }
    /// A name: matched closely, or a word in it starts with the query. A
    /// scattered match ("days until" in "LibreOffice Draw", "wea" in "Power &
    /// Battery") is noise.
    fn close(&mut self, text: &str, lower: &str) -> Option<i64> {
        let s = self.score(text)?;
        let w = word_start(text, lower);
        let close = 12 * lower.chars().filter(|c| !c.is_whitespace()).count() as i64;
        (w > 0 || (self.scattered && s >= close && starts_a_word(text, lower))).then_some(s * 3 + w)
    }
    /// A description or keywords: only when a word starts with the query.
    fn word(&mut self, text: &str, lower: &str) -> Option<i64> {
        if text.is_empty() {
            return None;
        }
        let w = word_start(text, lower);
        if w < 250 {
            return None;
        }
        self.score(text).map(|s| s + w / 2)
    }
}

/// Extra points when the query starts the name or one of its words
/// ("term" → Terminal, "edit" → Text Editor).
fn close_name(fz: &mut Fuzzy, text: &str, lower: &str) -> Option<i64> {
    if text.is_empty() { None } else { fz.close(text, lower) }
}

fn word_start(name: &str, q: &str) -> i64 {
    let (n, q) = (plain(name), plain(q));
    let q = q.as_str();
    if n.starts_with(q) {
        400
    } else if n.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(q)) {
        250
    } else if n.contains(q) {
        80
    } else {
        0
    }
}

/// Whether a word of the name starts as the query does.
fn starts_a_word(name: &str, q: &str) -> bool {
    let first = plain(q).chars().next();
    first.is_some() && plain(name).split(|c: char| !c.is_alphanumeric()).any(|w| w.chars().next() == first)
}

/// As written, without the Greek accents: "Ρυθμίσεις" is found by
/// "ρυθμισεις", as most people type it.
fn unaccented(text: &str) -> std::borrow::Cow<'_, str> {
    if text.is_ascii() { text.into() } else { text.chars().map(bare).collect::<String>().into() }
}

/// The Greek letter on each key of a Latin keyboard.
const KEYS: &str = "eεrρtτyυuθiιoοpπaαsσdδfφgγhηjξkκlλzζxχcψvωbβnνmμwς";
const ACCENTS: &str = "αάεέηήιίοόυύωώ";

/// What the same keys give with the other layout on: Greek for Latin letters
/// and Latin for Greek ones. None when it holds no letters, or both kinds.
fn other_layout(typed: &str) -> Option<String> {
    let pairs = |s: &str| -> Vec<(char, char)> {
        let c: Vec<char> = s.chars().collect();
        c.chunks(2).map(|p| (p[0], p[1])).collect()
    };
    let (keys, accents) = (pairs(KEYS), pairs(ACCENTS));
    let lower = typed.to_lowercase();
    let latin = lower.chars().any(|c| c.is_ascii_alphabetic());
    let greek = lower.chars().any(|c| ('ά'..='ώ').contains(&c));
    if latin == greek {
        return None;
    }
    let mut out = String::new();
    // The accent is typed first: ";a" is "ά".
    let mut accent = false;
    for c in lower.chars() {
        if latin && c == ';' {
            accent = true;
            continue;
        }
        if latin {
            let g = keys.iter().find(|(l, _)| *l == c).map_or(c, |(_, g)| *g);
            let with = accents.iter().find(|(plain, _)| accent && *plain == g).map(|(_, a)| *a);
            out.push(with.unwrap_or(g));
            accent = false;
        } else {
            let plain = accents.iter().find(|(_, a)| *a == c).map(|(p, _)| *p);
            if plain.is_some() {
                out.push(';');
            }
            let g = plain.unwrap_or(c);
            out.push(keys.iter().find(|(_, x)| *x == g).map_or(g, |(l, _)| *l));
        }
    }
    Some(out)
}

impl Engine {
    pub fn new(files: FileIndex, apps: Vec<App>, offers: Vec<Offer>, usage: Usage, recent: Option<PathBuf>) -> Self {
        Engine {
            files: RwLock::new(files),
            apps: RwLock::new(apps),
            offers: RwLock::new(offers),
            installed: RwLock::new(HashSet::new()),
            usage: Mutex::new(usage),
            recent,
            indexing: std::sync::atomic::AtomicBool::new(false),
            windows: RwLock::new(Vec::new()),
            show_windows: std::sync::atomic::AtomicBool::new(true),
            extensions: RwLock::new(Vec::new()),
            people: RwLock::new(Vec::new()),
            rates: RwLock::new(None),
        }
    }

    /// The extension a query is for: it starts with an active extension's
    /// keyword and a space. Returns the extension and what follows (the
    /// only thing it is ever told).
    pub fn route(&self, query: &str) -> Option<(Extension, String)> {
        let (keyword, rest) = query.trim_start().split_once(' ')?;
        if iliada_bundle::search::RESERVED.contains(&keyword) {
            return None;
        }
        let ext = self
            .extensions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|e| e.active() && e.keyword == keyword)?
            .clone();
        Some((ext, rest.trim().to_owned()))
    }

    /// The results for `query`, best first. When nothing on this computer
    /// matches, it may have been typed with the other keyboard layout on:
    /// "σεττινγσ" is "settings".
    pub fn search(&self, query: &str, homer: bool, limit: usize) -> Vec<Hit> {
        let hits = self.search_as_typed(query, homer, limit, true);
        let general = |h: &Hit| matches!(h.kind, Kind::Web | Kind::Homer);
        // What an extension answers, or `w ` finds, is not for other words.
        let asked_for = self.route(query).is_some() || query.trim_start().starts_with("w ");
        if asked_for || !hits.iter().all(general) {
            return hits;
        }
        let Some(other) = other_layout(query) else { return hits };
        // Only a guess, so only what starts like that: "wea" is "σεα", with
        // its letters here and there in "Σχετικά με".
        let mut found = self.search_as_typed(&other, false, limit, false);
        found.retain(|h| !general(h));
        found.truncate(limit.clamp(1, 50).saturating_sub(hits.len()));
        found.extend(hits);
        found
    }

    fn search_as_typed(&self, query: &str, homer: bool, limit: usize, scattered: bool) -> Vec<Hit> {
        let limit = limit.clamp(1, 50);
        // `w ` lists open windows only.
        if let Some(words) = query.trim_start().strip_prefix("w ") {
            return self.windows_only(words.trim(), limit);
        }
        // `<keyword> `: an extension answers (`Request::ExtensionQuery`).
        if self.route(query).is_some() {
            return Vec::new();
        }
        let q = query.trim();
        if q.is_empty() {
            return self.empty(limit);
        }
        if let Some(cmd) = q.strip_prefix('>') {
            return self.command(cmd.trim());
        }
        if let Some(words) = q.strip_prefix('?') {
            let mut v = vec![web_hit(words.trim())];
            if homer && !words.trim().is_empty() {
                v.push(homer_hit(words.trim()));
            }
            return v;
        }
        if q.starts_with('/') || q.starts_with("~/") || q == "~" {
            return browse(q, limit);
        }
        let lower = q.to_lowercase();
        let mut hits = Vec::new();
        if let Some((shown, copy)) = calc::answer(q) {
            hits.push(
                Hit::new(Kind::Answer, shown, Action::Copy(copy))
                    .subtitle("Enter copies the answer")
                    .icon_name("accessories-calculator")
                    .score(100_000),
            );
        } else if let Some(rates) = self.rates.read().unwrap_or_else(|e| e.into_inner()).as_ref()
            && let Some((shown, copy)) = crate::currency::answer(q, rates)
        {
            let source = format!("European Central Bank rate of {} · Enter copies the answer", rates.date);
            hits.push(
                Hit::new(Kind::Answer, shown, Action::Copy(copy))
                    .subtitle(source)
                    .icon_name("accessories-calculator")
                    .score(100_000),
            );
        }
        let usage = self.usage.lock().unwrap_or_else(|e| e.into_inner());
        let mut fz = Fuzzy::new(q);
        fz.scattered = scattered;

        let apps = self.apps.read().unwrap_or_else(|e| e.into_inner());
        for app in apps.iter() {
            let name = close_name(&mut fz, &app.name, &lower).max(close_name(&mut fz, &app.name_el, &lower));
            let other = [&app.generic, &app.keywords, &app.comment, &app.generic_el, &app.keywords_el, &app.comment_el]
                .iter()
                .filter(|t| !t.is_empty())
                .filter_map(|t| fz.word(t, &lower))
                .max();
            let best = match (name, other) {
                (Some(n), Some(o)) => n.max(o),
                (Some(n), None) => n,
                (None, Some(o)) => o,
                _ => continue,
            };
            let mut h = app.hit();
            h.score = 1200 + best + usage.boost(&h.key);
            hits.push(h);
        }
        if self.show_windows.load(std::sync::atomic::Ordering::Relaxed) {
            let mut found = Vec::new();
            for w in self.windows.read().unwrap_or_else(|e| e.into_inner()).iter() {
                if !listable(&w.app_id, &w.title) {
                    continue;
                }
                let app = app_for(&apps, &w.app_id);
                if app.is_some_and(|a| OPEN_ONCE.contains(&a.id.as_str())) {
                    continue;
                }
                let mut h = window_hit(w, app);
                let Some(best) = fz.close(&w.title, &lower).max(fz.close(&h.subtitle, &lower)) else { continue };
                let boost = app.map_or(0, |a| usage.boost(&format!("app:{}", a.id)));
                h.score = 1200 + WINDOW_LEAD + best + boost;
                found.push(h);
            }
            found.sort_by_key(|h| std::cmp::Reverse(h.score));
            found.truncate(WINDOWS);
            hits.extend(found);
        }
        drop(apps);
        let people = self.people.read().unwrap_or_else(|e| e.into_inner());
        let mut found: Vec<Hit> = people
            .iter()
            .filter_map(|p| {
                let mut h = p.hit();
                h.score = 1100 + p.fits(q)? + usage.boost(&h.key);
                Some(h)
            })
            .collect();
        found.sort_by_key(|h| std::cmp::Reverse(h.score));
        found.truncate(PEOPLE);
        hits.extend(found);
        for page in PAGES.iter().filter(|p| p.shown()) {
            if let Some(s) = close_name(&mut fz, page.title, &lower)
                .max(close_name(&mut fz, page.title_el(), &lower))
                .or_else(|| fz.word(page.words, &lower))
                .or_else(|| fz.word(page.words_el(), &lower))
            {
                let mut h = page.hit();
                h.score = 1000 + s + usage.boost(&h.key);
                hits.push(h);
            }
        }
        for a in ACTIONS {
            if let Some(s) = close_name(&mut fz, a.title, &lower)
                .max(close_name(&mut fz, a.title_el(), &lower))
                .or_else(|| fz.word(a.words, &lower))
                .or_else(|| fz.word(a.words_el(), &lower))
                && a.applies()
            {
                let mut h = a.hit();
                h.score = 950 + s + usage.boost(&h.key);
                hits.push(h);
            }
        }
        if q.chars().count() >= 2 {
            let files = self.files.read().unwrap_or_else(|e| e.into_inner());
            for f in files.search(q, FILES) {
                let path = files.path(f.entry);
                let mut h = file_hit(&path, files.is_dir(f.entry));
                h.score = 800 + f.score + usage.boost(&h.key);
                hits.push(h);
            }
            // agora: only good matches (the name starts with, or has a
            // word starting with, what is typed).
            let installed = self.installed.read().unwrap_or_else(|e| e.into_inner());
            for o in self.offers.read().unwrap_or_else(|e| e.into_inner()).iter() {
                if installed.contains(&o.name.to_lowercase()) {
                    continue;
                }
                let shown = iliada_types::lang::app_name(&o.name);
                let (w, name) =
                    [o.name.as_str(), shown].map(|n| (word_start(n, &lower), n)).into_iter().max().unwrap_or_default();
                if w >= 250
                    && let Some(s) = fz.score(name)
                {
                    hits.push(o.hit().score(700 + s + w / 2));
                } else if iliada_catalog::words::called(&o.id, q) {
                    hits.push(o.hit().score(700));
                }
            }
        }
        // Things chosen before that no source has now (a file outside the
        // home, a removed index entry that came back).
        for h in usage.top(50) {
            // As they were then: a contact may have changed, or be gone.
            if h.kind == Kind::Person {
                continue;
            }
            if let Some(s) = fz.close(&h.title, &lower) {
                let b = usage.boost(&h.key);
                hits.push(Hit { score: 900 + s + b, ..h });
            }
        }
        drop(usage);
        drop(people);

        hits.sort_by_key(|h| std::cmp::Reverse(h.score));
        let mut seen = HashSet::new();
        hits.retain(|h| h.key.is_empty() || seen.insert(h.key.clone()));
        hits.truncate(limit);

        if homer {
            let first = HOMER_FIRST.iter().any(|w| lower.starts_with(w)) || q.ends_with('?');
            // An answer or an agora app is a good find too.
            let weak = hits.first().is_none_or(|h| h.score < 1300 && !matches!(h.kind, Kind::Agora | Kind::Answer));
            if first {
                hits.insert(0, homer_hit(q));
                hits.truncate(limit);
            } else if weak {
                if hits.len() >= limit {
                    hits.pop();
                }
                hits.push(homer_hit(q));
            }
        }
        if hits.len() < limit && q.chars().count() >= 2 {
            hits.push(web_hit(q));
        }
        hits
    }

    /// `w `: open windows only. With nothing after it, every open window,
    /// the most recently focused first (then in the compositor's order).
    fn windows_only(&self, q: &str, limit: usize) -> Vec<Hit> {
        if !self.show_windows.load(std::sync::atomic::Ordering::Relaxed) {
            return Vec::new();
        }
        let apps = self.apps.read().unwrap_or_else(|e| e.into_inner());
        let windows = self.windows.read().unwrap_or_else(|e| e.into_inner());
        let open = windows.iter().filter(|w| listable(&w.app_id, &w.title));
        if q.is_empty() {
            let mut v: Vec<&Window> = open.collect();
            v.sort_by_key(|w| std::cmp::Reverse(w.focused));
            return v.into_iter().take(limit).map(|w| window_hit(w, app_for(&apps, &w.app_id))).collect();
        }
        let lower = q.to_lowercase();
        let mut fz = Fuzzy::new(q);
        let mut hits: Vec<Hit> = open
            .filter_map(|w| {
                let mut h = window_hit(w, app_for(&apps, &w.app_id));
                h.score = fz.close(&w.title, &lower).max(fz.close(&h.subtitle, &lower))?;
                Some(h)
            })
            .collect();
        hits.sort_by_key(|h| std::cmp::Reverse(h.score));
        hits.truncate(limit);
        hits
    }

    /// Nothing typed: what you use most, then recent files.
    fn empty(&self, limit: usize) -> Vec<Hit> {
        let mut hits = self.usage.lock().unwrap_or_else(|e| e.into_inner()).top(limit.min(8));
        hits.retain(|h| h.path().is_none_or(Path::exists));
        let people = self.people.read().unwrap_or_else(|e| e.into_inner());
        hits.retain_mut(|h| {
            if h.kind == Kind::Person {
                // As the contact is now, and not one that was removed.
                let Some(p) = people.iter().find(|p| p.key() == h.key) else { return false };
                *h = p.hit();
            }
            true
        });
        drop(people);
        let mut seen: HashSet<String> = hits.iter().map(|h| h.key.clone()).collect();
        if let Some(r) = &self.recent {
            for p in crate::recent::load(r, limit) {
                let h = file_hit(&p, p.is_dir())
                    .subtitle(format!("Recent · {}", p.parent().map(crate::tilde).unwrap_or_default()));
                if hits.len() < limit && seen.insert(h.key.clone()) {
                    hits.push(h);
                }
            }
        }
        hits
    }

    fn command(&self, cmd: &str) -> Vec<Hit> {
        if cmd.is_empty() {
            return vec![
                Hit::new(
                    Kind::Command,
                    "Type a command to run in Terminal",
                    Action::Run(actions::terminal_command("")),
                )
                .icon_name("utilities-terminal"),
            ];
        }
        vec![
            Hit::new(Kind::Command, format!("Run “{cmd}”"), Action::Run(actions::terminal_command(cmd)))
                .subtitle("In Terminal")
                .icon_name("utilities-terminal"),
        ]
    }

    /// Apps that open `path` (by its file type), its default first.
    pub fn open_with(&self, path: &Path) -> Vec<Hit> {
        let mime = mime_type(path);
        let wild = mime.as_deref().and_then(|m| m.split_once('/')).map(|(t, _)| format!("{t}/*"));
        let apps = self.apps.read().unwrap_or_else(|e| e.into_inner());
        let mut v: Vec<Hit> = apps
            .iter()
            .filter(|a| {
                a.mime.iter().any(|m| Some(m.as_str()) == mime.as_deref() || Some(m.as_str()) == wild.as_deref())
            })
            .map(|a| {
                let mut argv = a.exec.clone();
                argv.push(path.display().to_string());
                Hit {
                    action: Action::Run(argv), subtitle: crate::text("Open With", "Άνοιγμα με").into(), ..a.hit()
                }
            })
            .collect();
        v.sort_by(|a, b| a.title.cmp(&b.title));
        v
    }

    /// Choosing `hit` is remembered.
    pub fn used(&self, hit: &Hit) {
        let mut u = self.usage.lock().unwrap_or_else(|e| e.into_inner());
        u.used(hit);
        let _ = u.save();
    }
}

/// A file's type, as the desktop knows it (`xdg-mime`), from its name when
/// that fails.
fn mime_type(path: &Path) -> Option<String> {
    if let Ok(out) = std::process::Command::new("xdg-mime").args(["query", "filetype"]).arg(path).output()
        && out.status.success()
    {
        let m = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !m.is_empty() {
            return Some(m);
        }
    }
    if path.is_dir() {
        return Some("inode/directory".into());
    }
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    Some(
        match ext.as_str() {
            "txt" | "md" => "text/plain",
            "pdf" => "application/pdf",
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "mp3" => "audio/mpeg",
            "mp4" => "video/mp4",
            "html" => "text/html",
            _ => return None,
        }
        .into(),
    )
}

pub fn homer_hit(q: &str) -> Hit {
    let title = if crate::greek() {
        format!("Ρωτήστε τον Όμηρο «{q}»")
    } else {
        format!("Ask Homer “{q}”")
    };
    let subtitle = if crate::greek() {
        "Ο Όμηρος απαντά, ή το κάνει για εσάς"
    } else {
        "Homer answers, or does it for you"
    };
    Hit::new(Kind::Homer, title, Action::AskHomer(q.to_owned())).subtitle(subtitle).icon_name("org.iliada.Assistant")
}

pub fn web_hit(q: &str) -> Hit {
    let engine = SearchEngine::chosen();
    let title = if crate::greek() {
        if q.is_empty() {
            "Αναζήτηση στον ιστό".to_owned()
        } else {
            format!("Αναζήτηση στον ιστό για «{q}»")
        }
    } else if q.is_empty() {
        "Search the web".to_owned()
    } else {
        format!("Search the web for “{q}”")
    };
    Hit::new(Kind::Web, title, Action::Url(engine.address(q)))
        .subtitle(engine.name())
        .icon_name("web-browser")
        .score(-1)
}

/// `/` and `~/`: what is in a folder, narrowed by what follows the last
/// slash. Hidden entries only when that starts with a dot.
fn browse(q: &str, limit: usize) -> Vec<Hit> {
    let expanded = match q.strip_prefix('~') {
        Some(rest) => match crate::home() {
            Some(h) => format!("{}{rest}", h.display()),
            None => return Vec::new(),
        },
        None => q.to_owned(),
    };
    let (dir, part) = match expanded.rfind('/') {
        Some(i) => (&expanded[..=i], &expanded[i + 1..]),
        None => return Vec::new(),
    };
    let part = plain(part);
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<(bool, bool, String, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let l = plain(&name);
            if name.starts_with('.') && !part.starts_with('.') {
                return None;
            }
            if !l.contains(&part) {
                return None;
            }
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            Some((!l.starts_with(&part), !is_dir, l, e.path()))
        })
        .collect();
    v.sort();
    let mut hits: Vec<Hit> = Vec::new();
    if part.is_empty() {
        hits.push(file_hit(Path::new(dir), true).subtitle("This folder"));
    }
    hits.extend(v.into_iter().take(limit).map(|(_, file, _, p)| file_hit(&p, !file)));
    hits.truncate(limit);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::parse_entry;

    fn engine() -> Engine {
        let mut files = FileIndex::new("/home/a");
        for (p, d) in [("Documents", true), ("Documents/terminal-notes.md", false), ("firefox-download.zip", false)] {
            files.insert(&Path::new("/home/a").join(p), d);
        }
        let apps = [
            "Terminal|cosmic-term|Use the command line|Τερματικό",
            "Files|cosmic-files|Browse files|Αρχεία",
            "Settings|cosmic-settings|Change settings|Ρυθμίσεις",
            "Firefox|firefox|Web Browser|",
        ]
        .iter()
        .map(|s| {
            let p: Vec<_> = s.split('|').collect();
            parse_entry(
                p[1],
                &format!(
                    "[Desktop Entry]\nType=Application\nName={}\nName[el]={}\nExec={}\nComment={}\n",
                    p[0], p[3], p[1], p[2]
                ),
            )
            .unwrap()
        })
        .collect();
        let offers = vec![
            Offer {
                id: "org.gimp.GIMP".into(),
                name: "GIMP".into(),
                summary: "Photos".into(),
                category: String::new(),
            },
            Offer {
                id: "org.debian.firefox-esr".into(),
                name: "Firefox".into(),
                summary: "Browse the web".into(),
                category: "Internet".into(),
            },
        ];
        let dir = tempfile::tempdir().unwrap();
        let usage = Usage::load(&dir.path().join("u.json"));
        Engine::new(files, apps, offers, usage, None)
    }

    fn window(title: &str, app_id: &str, identifier: &str, focused: u64) -> Window {
        Window { title: title.into(), app_id: app_id.into(), identifier: identifier.into(), focused }
    }

    fn with_windows() -> Engine {
        let e = engine();
        *e.windows.write().unwrap() = vec![
            window("Inbox (3) - Mail", "firefox", "w1", 2),
            window("notes.md", "cosmic-term", "w2", 0),
            window("Allow Firefox to use the camera?", "org.iliada.Prompt", "w3", 3),
            window("Rust docs", "org.mozilla.firefox", "w4", 5),
        ];
        e
    }

    fn titles(e: &Engine, q: &str, homer: bool) -> Vec<String> {
        e.search(q, homer, 8).into_iter().map(|h| h.title).collect()
    }

    #[test]
    fn everyday_words_find_what_the_computer_does() {
        let e = engine();
        for (typed, first) in [
            ("trash", "Trash"),
            ("recycle", "Trash"),
            ("print", "Printers"),
            ("printer", "Printers"),
            ("printers", "Printers"),
            ("εκτυπωτής", "Printers"),
            ("εκτυπωτης", "Printers"),
            ("καδος", "Trash"),
        ] {
            assert_eq!(titles(&e, typed, false)[0], first, "{typed}");
        }
        assert_eq!(titles(&e, "screenshot", false)[0], "Take a Screenshot");
        // Every action has a Greek name and words.
        for a in crate::settings::ACTIONS {
            assert!(!a.title_el().is_empty() && !a.words_el().is_empty(), "{}", a.title);
        }
    }

    /// Homer opens what is asked for by its name in either language.
    #[test]
    fn a_result_knows_its_name_in_the_other_language() {
        let e = engine();
        for (typed, title, other) in
            [("files", "Files", "Αρχεία"), ("ρυθμίσεις", "Settings", "Ρυθμίσεις"), ("displays", "Displays", "Οθόνες")]
        {
            let hit = e.search(typed, false, 8).into_iter().find(|h| h.title == title).unwrap();
            assert_eq!(hit.also, [other], "{typed}");
        }
        assert!(e.search("firefox", false, 8)[0].also.is_empty());
    }

    #[test]
    fn letters_from_the_middle_of_a_name_do_not_find_it() {
        let found = |q: &str, name: &str| Fuzzy::new(q).close(name, q).is_some();
        assert!(!found("wea", "Power & Battery"));
        assert!(found("pow", "Power & Battery"));
        assert!(found("bat", "Power & Battery"));
        assert!(found("setings", "Settings"));
        assert!(found("αρχεια", "Αρχεία"));
        assert!(found("αγορα", "Άγορα"));
        for typed in ["wea", "weat", "weather"] {
            let hits = engine().search(typed, false, 8);
            assert!(!hits.iter().any(|h| matches!(h.kind, Kind::Setting | Kind::Action)), "{typed}: {hits:?}");
        }
    }

    #[test]
    fn everyday_words_find_apps_in_agora() {
        assert!(titles(&engine(), "browser", false).contains(&"Firefox".to_owned()));
    }

    #[test]
    fn an_app_in_agora_is_found_and_shown_by_its_greek_name() {
        let e = engine();
        let chess = |name: &str| Offer {
            name: name.into(),
            id: "org.x".into(),
            summary: String::new(),
            category: String::new(),
        };
        e.offers.write().unwrap().push(chess("Chess"));
        let greek = |typed: &str| iliada_types::lang::with(true, || titles(&e, typed, false));
        assert!(greek("σκακι").contains(&"Σκάκι".to_owned()));
        assert!(greek("chess").contains(&"Σκάκι".to_owned()), "by its English name too");
        assert!(titles(&e, "chess", false).contains(&"Chess".to_owned()));
    }

    #[test]
    fn apps_before_files() {
        let e = engine();
        let t = titles(&e, "term", false);
        assert_eq!(t[0], "Terminal");
        assert!(t.contains(&"terminal-notes.md".to_owned()));
        assert_eq!(titles(&e, "fire", false)[0], "Firefox");
        assert_eq!(titles(&e, "gimp", false)[0], "GIMP");
    }

    #[test]
    fn answers_and_settings() {
        let e = engine();
        assert_eq!(titles(&e, "2+3", false)[0], "= 5");
        let answer = &e.search("2+3", false, 8)[0];
        assert_eq!(answer.icon, Some(Icon::Name("accessories-calculator".into())));
        assert_eq!(titles(&e, "wifi", false)[0], "Wi-Fi");
        assert!(titles(&e, "dark", false).contains(&"Dark Mode".to_owned()));
        assert_eq!(titles(&e, "ρυθμίσεις", false)[0], "Settings");
        assert_eq!(titles(&e, "αρχεία", false)[0], "Files");
        assert_eq!(titles(&e, "όμηρος", false)[0], "Homer Settings");
    }

    #[test]
    fn words_typed_with_the_other_layout_are_found() {
        assert_eq!(other_layout("σεττινγσ").as_deref(), Some("settings"));
        assert_eq!(other_layout("arxe;ia").as_deref(), Some("αρχεία"));
        assert_eq!(other_layout("2+3"), None);
        assert_eq!(other_layout("wifi σπίτι"), None);

        let e = engine();
        assert_eq!(titles(&e, "σεττινγσ", true)[0], "Settings");
        assert_eq!(titles(&e, "τερμιναλ", false)[0], "Terminal");
        assert_eq!(titles(&e, "arxe;ia", false)[0], "Files");
        // As typed comes first, and the web search keeps what was typed.
        assert_eq!(titles(&e, "term", false)[0], "Terminal");
        assert!(titles(&e, "qwxz", false).iter().all(|t| t.contains("qwxz")));
    }

    #[test]
    fn homer_row() {
        let e = engine();
        // Nothing good found: Homer is offered (when he is on).
        assert!(titles(&e, "qwxz", true).iter().any(|t| t.starts_with("Ask Homer")));
        assert!(!titles(&e, "qwxz", false).iter().any(|t| t.starts_with("Ask Homer")));
        // A good match: no Homer row.
        assert!(!titles(&e, "terminal", true).iter().any(|t| t.starts_with("Ask Homer")));
        // A question or a reminder: Homer first.
        assert!(titles(&e, "remind me to call mum at 6", true)[0].starts_with("Ask Homer"));
        assert!(titles(&e, "is it raining in Nicosia?", true)[0].starts_with("Ask Homer"));
    }

    #[test]
    fn prefixes() {
        let e = engine();
        let h = e.search("> ls -l", false, 8);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].kind, Kind::Command);
        let h = e.search("?rust iced", false, 8);
        assert_eq!(h[0].action, Action::Url(SearchEngine::chosen().address("rust iced")));
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("Alpha")).unwrap();
        std::fs::write(d.path().join("alpine.txt"), "").unwrap();
        std::fs::write(d.path().join(".hidden"), "").unwrap();
        let h = e.search(&format!("{}/al", d.path().display()), false, 8);
        assert_eq!(h.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), vec!["Alpha", "alpine.txt"]);
        let h = e.search(&format!("{}/", d.path().display()), false, 8);
        assert_eq!(h.len(), 3);
        // `w `: open windows only, the most recently focused first; never a
        // protected one.
        let e = with_windows();
        let h = e.search("w ", false, 8);
        assert!(h.iter().all(|h| h.kind == Kind::Window));
        assert_eq!(
            h.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(),
            ["Rust docs", "Inbox (3) - Mail", "notes.md"]
        );
        let h = e.search("w term", false, 8);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].action, Action::FocusWindow { identifier: "w2".into() });
        assert!(e.search("w camera", false, 8).is_empty());
        // "w" alone is an ordinary search.
        assert!(e.search("w", false, 8).iter().any(|h| h.kind != Kind::Window));
    }

    fn extension(id: &str, keyword: &str, enabled: bool, clashes_with: Option<&str>) -> Extension {
        Extension {
            id: id.into(),
            title: id.to_uppercase(),
            placeholder: None,
            keyword: keyword.into(),
            declared_keyword: keyword.into(),
            enabled,
            network: false,
            clashes_with: clashes_with.map(str::to_owned),
            bundle: format!("/Applications/{id}.app").into(),
        }
    }

    #[test]
    fn keywords_route_to_extensions() {
        let e = engine();
        *e.extensions.write().unwrap() = vec![
            extension("color", "color", true, None),
            extension("gh", "gh", true, None),
            extension("hub", "gh", true, Some("GH")),
            extension("off", "tr", false, None),
        ];
        let route = |q: &str| e.route(q).map(|(x, rest)| (x.id, rest));
        assert_eq!(route("color #ff0000"), Some(("color".into(), "#ff0000".into())));
        assert_eq!(route("  gh  ripgrep tools "), Some(("gh".into(), "ripgrep tools".into())));
        assert_eq!(route("gh "), Some(("gh".into(), String::new())));
        // Only the keyword and a space: "gh" alone, "ghost" and "GH x" are
        // ordinary searches.
        assert_eq!(route("gh"), None);
        assert_eq!(route("ghost town"), None);
        assert_eq!(route("GH x"), None);
        // Turned off: an ordinary search.
        assert_eq!(route("tr hello"), None);
        assert!(!e.search("tr hello", false, 8).is_empty());
        // An extension query is never searched anywhere else.
        assert!(e.search("color red", false, 8).is_empty());
        // Search's own prefixes win, whatever an extension claims.
        *e.extensions.write().unwrap() = vec![extension("bad", "w", true, None)];
        assert_eq!(route("w firefox"), None);
    }

    #[test]
    fn homer_is_listed_once() {
        let e = engine();
        let entry = "[Desktop Entry]\nType=Application\nName=Homer\nExec=iliada-assistant-app\n";
        e.apps.write().unwrap().push(parse_entry("org.iliada.Assistant", entry).unwrap());
        *e.windows.write().unwrap() = vec![window("Homer", "org.iliada.Assistant", "h1", 1)];
        let h = e.search("homer", false, 8);
        assert_eq!(h[0].kind, Kind::App);
        assert_eq!(h.iter().filter(|h| h.title == "Homer").count(), 1);
        // The same for Welcome, whose window says more than its name.
        let entry = "[Desktop Entry]\nType=Application\nName=Welcome\nExec=iliada-setup\n";
        e.apps.write().unwrap().push(parse_entry("org.iliada.Setup", entry).unwrap());
        e.windows.write().unwrap().push(window("Welcome to Iliada", "org.iliada.Setup", "s1", 2));
        let welcome = e.search("welcome", false, 8);
        assert!(!welcome.iter().any(|h| h.kind == Kind::Window) && welcome[0].title == "Welcome");
        // His Settings page says that it is one.
        assert!(h.iter().any(|h| h.kind == Kind::Setting && h.title == "Homer Settings"));
        // Asked for the open windows, his is there.
        assert_eq!(e.search("w homer", false, 8)[0].kind, Kind::Window);
    }

    #[test]
    fn open_windows_come_before_their_app() {
        let e = with_windows();
        let h = e.search("firefox", false, 8);
        assert_eq!(h[0].kind, Kind::Window);
        assert_eq!(h[0].subtitle, "Firefox");
        let app = h.iter().position(|h| h.kind == Kind::App && h.title == "Firefox").unwrap();
        assert!(h[..app].iter().all(|h| h.kind == Kind::Window));
        assert_eq!(app, 2, "both Firefox windows, then the app");
        // By title.
        assert_eq!(e.search("inbox", false, 8)[0].title, "Inbox (3) - Mail");
        // The prompt never shows, even when its title matches.
        assert!(!e.search("camera", false, 8).iter().any(|h| h.kind == Kind::Window));
        // Turned off in Settings: no windows at all.
        e.show_windows.store(false, std::sync::atomic::Ordering::Relaxed);
        assert!(!e.search("firefox", false, 8).iter().any(|h| h.kind == Kind::Window));
        assert!(e.search("w ", false, 8).is_empty());
    }

    #[test]
    fn usage_lifts_and_fills_the_empty_search() {
        let e = engine();
        let h = e.search("files", false, 8).into_iter().find(|h| h.title == "Files").unwrap();
        let before = h.score;
        let dir = tempfile::tempdir().unwrap();
        *e.usage.lock().unwrap() = Usage::load(&dir.path().join("u.json"));
        e.used(&h);
        let after = e.search("files", false, 8).into_iter().find(|h| h.title == "Files").unwrap().score;
        assert!(after > before);
        assert_eq!(e.search("", false, 8)[0].title, "Files");
    }

    #[test]
    fn people_are_found_until_they_are_removed() {
        let e = engine();
        let maria = Person { id: "a1".into(), name: "Maria Papa".into(), details: Vec::new() };
        *e.people.write().unwrap() = vec![maria];
        let h = e.search("maria", false, 8);
        assert_eq!((h[0].kind, h[0].title.as_str()), (Kind::Person, "Maria Papa"));
        assert!(!e.search("firefox", false, 8).iter().any(|h| h.kind == Kind::Person));
        // Chosen before: shown with nothing typed, by the name they have now.
        e.usage.lock().unwrap().used(&h[0]);
        e.people.write().unwrap()[0].name = "Maria Lee".into();
        assert_eq!(e.search("", false, 8)[0].title, "Maria Lee");
        assert!(!e.search("papa", false, 8).iter().any(|h| h.kind == Kind::Person));
        e.people.write().unwrap().clear();
        for said in ["", "maria"] {
            assert!(!e.search(said, false, 8).iter().any(|h| h.kind == Kind::Person), "{said:?}");
        }
    }
}
