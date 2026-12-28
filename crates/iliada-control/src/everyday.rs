//! The browser the person already uses, signed in: through the "Homer for
//! Iliada" extension, which they add once (crates/iliada-control/extension).
//!
//! `iliada-run` gives a browser one folder of its own
//! (`$XDG_RUNTIME_DIR/iliada/browsers/<app>`), and this service listens in
//! it. So the socket says which browser it is, and the browser cannot
//! pretend to be another. It only answers: whatever else it sends is
//! dropped. What Homer may do there is asked and remembered apart from his
//! own Chrome window ([`key`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use iliada_bundle::policy::OWN_BROWSING;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

/// The most one browser may send for one answer.
const LARGEST: u64 = 8 * 1024 * 1024;

/// The person's answer about their own browser, apart from Homer's window.
pub fn key(app: &str) -> String {
    format!("{OWN_BROWSING}{app}")
}

pub fn is_key(key: &str) -> bool {
    key.starts_with(OWN_BROWSING)
}

/// How a tool asks for the person's own browser, whichever it is.
pub const MINE: &str = "mine";

/// Said when the one asked for, or any at all, is not installed.
pub fn not_there(wanted: &str) -> String {
    let which = if wanted == MINE { "no browser".to_owned() } else { format!("no browser called {wanted:?}") };
    format!(
        "There is {which} in Applications. Use Homer's own window (leave out browser), or offer to install one \
         (install_app)."
    )
}

/// Said when the person has just let Homer use a browser that has not got the
/// extension yet: it gets it when it starts.
pub fn starts_with_it(name: &str) -> String {
    format!(
        "The person let you use their {name}. It gets Homer's extension the next time it opens: if it is open now, \
         ask them to close it (their tabs come back) and open it again; if not, open it. Then try again."
    )
}

/// Said when their browser only takes extensions from its maker (Firefox).
pub fn cannot_get_it(name: &str) -> String {
    format!(
        "The person's browser is {name}, which cannot get Homer's extension yet. Use Homer's own window (leave out \
         browser)."
    )
}

/// Which of the apps in Applications (id and name) a request for the
/// person's own browser means: the one it names, else one that is open
/// (`windows`: the app ids of the open windows), else the one that opens
/// links (`default`: its launcher's file name; it comes first among several
/// open ones too).
pub fn wanted_browser(
    apps: &[(String, String)],
    wanted: &str,
    windows: &[String],
    default: Option<&str>,
) -> Option<(String, String)> {
    let browsers: Vec<_> = apps.iter().filter(|(id, _)| BROWSERS.contains(&short_name(id).as_str())).collect();
    if wanted != MINE {
        let named = |(id, name): &&&(String, String)| {
            short_name(id).eq_ignore_ascii_case(wanted) || name.eq_ignore_ascii_case(wanted) || id == wanted
        };
        return browsers.iter().find(named).map(|b| (**b).clone());
    }
    let launcher = |id: &str| format!("iliada-{id}");
    let of = |app: &str| browsers.iter().find(|(id, _)| launcher(id) == app);
    let default = default.map(|d| d.trim_end_matches(".desktop"));
    let open: Vec<_> = windows.iter().map(String::as_str).filter(|w| of(w).is_some()).collect();
    default
        .filter(|d| open.contains(d))
        .or(open.first().copied())
        .or(default)
        .and_then(of)
        .or_else(|| browsers.iter().min_by_key(|(id, _)| BROWSERS.iter().position(|b| *b == short_name(id))))
        .map(|b| (**b).clone())
}

/// Whether Iliada can add the extension to it: Chrome takes it from the
/// computer, Firefox only from Mozilla.
pub fn can_be_added(app: &str) -> bool {
    matches!(short_name(app).as_str(), "chrome" | "chromium")
}

/// What opens links, from a `mimeapps.list`.
pub fn opens_links(mimeapps: &str) -> Option<&str> {
    mimeapps
        .lines()
        .skip_while(|l| l.trim() != "[Default Applications]")
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .find_map(|l| l.strip_prefix("x-scheme-handler/https="))
        .and_then(|v| v.split(';').next())
        .filter(|v| !v.is_empty())
}

/// Whether a request is about the person's own browser: by its tab, or
/// because it says so.
pub fn meant(input: &Value) -> bool {
    match input["tab"].as_str().filter(|t| !t.is_empty()) {
        Some(t) => is_tab(t),
        None => input["browser"].as_str().is_some_and(|b| !b.is_empty() && b != "homer"),
    }
}

/// What pressing an element would do, from everything it says about itself.
/// A button that says nothing is asked about too: in a browser where the
/// person is signed in, it may be the one that sends.
pub fn consequence_of_click(e: &Value) -> Option<(&'static str, String)> {
    let text = |k: &str| e[k].as_str().unwrap_or("");
    let (label, site) = (text("label"), text("site"));
    let kind = crate::risk::classify(text("says"))
        .or_else(|| crate::risk::classify(label))
        .or_else(|| (e["submits"] == true && e["form"] == "post").then_some("submit"))
        .or_else(|| (label.is_empty() && e["button"] == true).then_some("unknown"))?;
    let what = if label.is_empty() { "Click a button".to_owned() } else { format!("Click “{label}”") };
    Some((kind, if site.is_empty() { what } else { format!("{what} on {site}") }))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug)]
struct Line {
    app: String,
    name: String,
    /// How its tabs are called: "chrome:12".
    short: String,
    ask: mpsc::UnboundedSender<String>,
    waiting: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>,
}

/// The browsers that are open and have the extension.
#[derive(Debug, Default)]
pub struct Everyday {
    lines: Mutex<HashMap<u64, Arc<Line>>>,
    listening: Mutex<HashMap<PathBuf, tokio::task::JoinHandle<()>>>,
    next: AtomicU64,
}

/// One of the person's browsers.
#[derive(Debug, Clone)]
pub struct Browser {
    pub app: String,
    pub name: String,
    line: Arc<Line>,
}

impl Everyday {
    /// Listens in every browser's folder that is there. Called now and then:
    /// a folder appears when its browser starts.
    pub fn look(self: &Arc<Self>, browsers: &Path) {
        for e in std::fs::read_dir(browsers).into_iter().flatten().flatten() {
            let path = e.path().join("line.sock");
            let mut listening = lock(&self.listening);
            if path.exists() && listening.get(&path).is_some_and(|t| !t.is_finished()) {
                continue;
            }
            let Some(app) = e.file_name().to_str().map(str::to_owned) else { continue };
            let name = std::fs::read_to_string(e.path().join("name")).unwrap_or_else(|_| app.clone());
            let _ = std::fs::remove_file(&path);
            let listener = match tokio::net::UnixListener::bind(&path) {
                Ok(l) => l,
                Err(e) => {
                    tracing::warn!(path = %path.display(), "not listening: {e}");
                    continue;
                }
            };
            let me = self.clone();
            let task = tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(me.clone().serve(stream, app.clone(), name.trim().to_owned()));
                }
            });
            if let Some(old) = listening.insert(path, task) {
                old.abort();
            }
        }
    }

    async fn serve(self: Arc<Self>, stream: tokio::net::UnixStream, app: String, name: String) {
        let (r, mut w) = stream.into_split();
        let (ask, mut asked) = mpsc::unbounded_channel::<String>();
        let waiting = Arc::new(Mutex::new(HashMap::new()));
        let me = self.next.fetch_add(1, Ordering::Relaxed);
        let short = {
            let mut lines = lock(&self.lines);
            let base = short_name(&app);
            let short = (1..)
                .map(|n| if n == 1 { base.clone() } else { format!("{base}{n}") })
                .find(|s| lines.values().all(|l| l.short != *s))
                .unwrap_or_default();
            lines.insert(me, Arc::new(Line { app, name, short: short.clone(), ask, waiting: waiting.clone() }));
            short
        };
        tracing::info!(browser = short, "the person's browser is there");
        let mut r = BufReader::new(r);
        let mut line = Vec::new();
        loop {
            let read = async {
                line.clear();
                (&mut r).take(LARGEST).read_until(b'\n', &mut line).await.map(|n| n > 0 && line.ends_with(b"\n"))
            };
            tokio::select! {
                q = asked.recv() => {
                    let Some(q) = q else { break };
                    if w.write_all(q.as_bytes()).await.is_err() { break }
                }
                got = read => {
                    if !matches!(got, Ok(true)) { break }
                    if let Ok(v) = serde_json::from_slice::<Value>(&line)
                        && let Some(id) = v["id"].as_u64()
                        && let Some(to) = lock(&waiting).remove(&id)
                    {
                        let _ = to.send(v);
                    }
                }
            }
        }
        lock(&self.lines).remove(&me);
        // Whoever still waits is told: their senders go.
        lock(&waiting).clear();
    }

    pub fn browsers(&self) -> Vec<Browser> {
        let mut all: Vec<Browser> = lock(&self.lines)
            .values()
            .map(|l| Browser { app: l.app.clone(), name: l.name.clone(), line: l.clone() })
            .collect();
        all.sort_by(|a, b| a.line.short.cmp(&b.line.short));
        all
    }

    /// The browser and the tab that "chrome:12" means.
    pub fn tab(&self, id: &str) -> Option<(Browser, i64)> {
        let (short, n) = id.split_once(':')?;
        Some((self.browsers().into_iter().find(|b| b.line.short == short)?, n.parse().ok()?))
    }
}

/// Whether `id` names a tab of the person's own browser.
pub fn is_tab(id: &str) -> bool {
    id.contains(':')
}

/// Those there are names for, the likeliest first.
const BROWSERS: [&str; 6] = ["chrome", "chromium", "firefox", "brave", "edge", "vivaldi"];

/// "org.debian.google-chrome" is "chrome".
fn short_name(app: &str) -> String {
    let last = app.rsplit('.').next().unwrap_or(app).to_lowercase();
    BROWSERS
        .iter()
        .find(|n| last.contains(**n))
        .map_or_else(|| last.chars().filter(char::is_ascii_alphanumeric).collect(), |n| (*n).to_owned())
}

impl Browser {
    pub fn is_called(&self, name: &str) -> bool {
        self.line.short.eq_ignore_ascii_case(name) || self.name.eq_ignore_ascii_case(name) || self.app == name
    }

    pub fn tab_id(&self, n: &Value) -> String {
        format!("{}:{n}", self.line.short)
    }

    pub async fn ask(&self, what: &str, mut details: Value) -> Result<Value> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        details["id"] = json!(id);
        details["do"] = json!(what);
        let (tx, rx) = oneshot::channel();
        lock(&self.line.waiting).insert(id, tx);
        let gone = || format!("{} was closed", self.name);
        self.line.ask.send(format!("{details}\n")).ok().with_context(gone)?;
        let answer = tokio::time::timeout(Duration::from_secs(20), rx).await;
        lock(&self.line.waiting).remove(&id);
        let answer = answer.with_context(|| format!("{} did not answer", self.name))?.ok().with_context(gone)?;
        if let Some(e) = answer["error"].as_str() {
            bail!("{e}");
        }
        Ok(answer["value"].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A browser that answers with `reply`, connected through its folder.
    async fn open(dir: &Path, app: &str, reply: impl Fn(Value) -> String + Send + 'static) {
        let s = tokio::net::UnixStream::connect(dir.join(app).join("line.sock")).await.unwrap();
        tokio::spawn(async move {
            let (r, mut w) = s.into_split();
            let mut lines = BufReader::new(r).lines();
            // Nobody asked for this: it changes nothing.
            w.write_all(b"{\"id\":999999,\"value\":1}\nnonsense\n{\"do\":\"tabs\"}\n").await.unwrap();
            while let Ok(Some(l)) = lines.next_line().await {
                let out = reply(serde_json::from_str(&l).unwrap());
                if out.is_empty() || w.write_all(out.as_bytes()).await.is_err() {
                    break;
                }
            }
        });
    }

    async fn until(e: &Everyday, n: usize) {
        for _ in 0..200 {
            if e.browsers().len() == n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{} browsers, not {n}", e.browsers().len());
    }

    fn folders(names: &[(&str, &str)]) -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        for (app, name) in names {
            std::fs::create_dir(t.path().join(app)).unwrap();
            std::fs::write(t.path().join(app).join("name"), name).unwrap();
        }
        t
    }

    #[tokio::test]
    async fn each_browser_answers_for_itself() {
        let t = folders(&[("org.debian.google-chrome", "Google Chrome\n"), ("org.mozilla.firefox", "Firefox")]);
        let e = Arc::new(Everyday::default());
        e.look(t.path());
        e.look(t.path());
        for app in ["org.debian.google-chrome", "org.mozilla.firefox"] {
            open(t.path(), app, move |q| format!("{}\n", json!({ "id": q["id"], "value": [app, q["do"], q["tab"]] })))
                .await;
        }
        until(&e, 2).await;
        let (b, n) = e.tab("firefox:12").unwrap();
        assert_eq!((b.name.as_str(), n), ("Firefox", 12));
        assert_eq!(b.ask("read", json!({ "tab": n })).await.unwrap(), json!(["org.mozilla.firefox", "read", 12]));
        assert_eq!(e.tab("chrome:1").unwrap().0.name, "Google Chrome");
        for none in ["safari:1", "chrome:x", "t1", "e12", ""] {
            assert!(e.tab(none).is_none(), "{none}");
        }
    }

    #[tokio::test]
    async fn a_refusal_and_a_closed_browser_are_said() {
        let t = folders(&[("org.mozilla.firefox", "Firefox")]);
        let e = Arc::new(Everyday::default());
        e.look(t.path());
        open(t.path(), "org.mozilla.firefox", |q| match q["do"].as_str() {
            Some("read") => format!("{}\n", json!({ "id": q["id"], "error": "not that page" })),
            _ => String::new(),
        })
        .await;
        until(&e, 1).await;
        let b = e.browsers().remove(0);
        assert_eq!(b.ask("read", json!({})).await.unwrap_err().to_string(), "not that page");
        assert_eq!(b.ask("click", json!({})).await.unwrap_err().to_string(), "Firefox was closed");
        until(&e, 0).await;
        assert_eq!(b.ask("read", json!({})).await.unwrap_err().to_string(), "Firefox was closed");
        // Its folder is made anew at the next start.
        std::fs::remove_file(t.path().join("org.mozilla.firefox/line.sock")).unwrap();
        e.look(t.path());
        open(t.path(), "org.mozilla.firefox", |_| String::new()).await;
        until(&e, 1).await;
    }

    #[test]
    fn a_button_is_asked_about_by_all_it_says() {
        let of = |e: Value| consequence_of_click(&e).map(|(k, w)| format!("{k}: {w}"));
        assert_eq!(
            of(json!({ "label": "Next", "says": "Next | Pay now", "site": "shop.example" })).unwrap(),
            "purchase: Click “Next” on shop.example"
        );
        assert_eq!(of(json!({ "label": "Go", "submits": true, "form": "post" })).unwrap(), "submit: Click “Go”");
        assert_eq!(
            of(json!({ "label": "", "button": true, "site": "a.b" })).unwrap(),
            "unknown: Click a button on a.b"
        );
        assert_eq!(of(json!({ "label": "Inbox", "says": "Inbox", "button": true })), None);
    }

    #[test]
    fn the_persons_browser_is_the_one_they_use() {
        let apps: Vec<(String, String)> = ["org.mozilla.firefox", "org.debian.chromium", "org.debian.google-chrome"]
            .map(|i| (i.to_owned(), i.to_owned()))
            .into();
        let of = |n: usize, wanted: &str, windows: &[&str], default| {
            let windows: Vec<String> = windows.iter().map(|w| (*w).to_owned()).collect();
            wanted_browser(&apps[..n], wanted, &windows, default).map(|a| a.0)
        };
        let (firefox, chromium, chrome) = (apps[0].0.as_str(), apps[1].0.as_str(), apps[2].0.as_str());
        assert_eq!(of(3, MINE, &[], None).as_deref(), Some(chrome));
        assert_eq!(of(2, MINE, &[], None).as_deref(), Some(chromium));
        assert_eq!(of(0, MINE, &[], None), None);
        assert!(not_there(MINE).starts_with("There is no browser in Applications"));
        assert!(not_there("Brave").contains("\"Brave\""));
        // Chrome is there and never used: the open one is meant.
        let windows = ["org.iliada.Setup", "iliada-org.debian.chromium", "iliada-org.mozilla.firefox"];
        assert_eq!(of(3, MINE, &windows, Some("iliada-org.debian.google-chrome.desktop")).as_deref(), Some(chromium));
        // Two are open: the one that opens links.
        assert_eq!(of(3, MINE, &windows, Some("iliada-org.mozilla.firefox.desktop")).as_deref(), Some(firefox));
        // None is open: the same.
        assert_eq!(of(3, MINE, &[], Some("iliada-org.mozilla.firefox.desktop")).as_deref(), Some(firefox));
        assert_eq!(of(3, MINE, &[], Some("org.iliada.WebLinks.desktop")).as_deref(), Some(chrome));
        // Named: that one, whatever is open.
        assert_eq!(of(3, "Chrome", &windows, None).as_deref(), Some(chrome));
        assert_eq!(of(1, "chrome", &windows, None), None);
        assert!(can_be_added(chrome) && can_be_added(chromium) && !can_be_added(firefox));
        assert_eq!(short_name(chromium), "chromium");
    }

    #[test]
    fn the_app_for_links_is_read_from_the_persons_settings() {
        let list = "[Added Associations]\nx-scheme-handler/https=a.desktop;\n\n[Default Applications]\n\
                    text/html=c.desktop\nx-scheme-handler/https=b.desktop;a.desktop;\n";
        assert_eq!(opens_links(list), Some("b.desktop"));
        assert_eq!(opens_links("[Default Applications]\ntext/html=c.desktop\n[X]\nx-scheme-handler/https=a"), None);
        assert_eq!(opens_links(""), None);
    }

    #[test]
    fn homers_window_is_used_unless_the_persons_is_meant() {
        for (input, own) in [
            (json!({}), false),
            (json!({ "browser": "homer" }), false),
            (json!({ "browser": "mine" }), true),
            (json!({ "browser": "firefox" }), true),
            (json!({ "tab": "t1", "browser": "mine" }), false),
            (json!({ "tab": "firefox:3" }), true),
        ] {
            assert_eq!(meant(&input), own, "{input}");
        }
    }
}
