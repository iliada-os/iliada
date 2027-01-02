//! Plain requests, done at once: "search for rust iced", "open Files",
//! "volume 40", "dark mode". They say exactly what to do, so there is
//! nothing to ask the model, and nothing to wait for.
//!
//! [`parse`] only takes a sentence it understands whole. Anything else, and
//! anything with a second step ("search for flights and email them to me"),
//! goes to the model as before.

use iliada_types::web::SearchEngine;
use serde_json::{Value, json};

/// A tool to run now (`tools.rs`) and its input.
#[derive(Debug, Clone, PartialEq)]
pub struct Quick {
    pub tool: &'static str,
    pub input: Value,
}

fn quick(tool: &'static str, input: Value) -> Option<Quick> {
    Some(Quick { tool, input })
}

/// Lower case and without Greek accents, letter for letter: a position in
/// it is the same position in the original (in characters).
fn plain(text: &str) -> Vec<char> {
    let small = |c: char| iliada_types::text::bare(c.to_lowercase().next().unwrap_or(c));
    text.chars().map(small).map(|c| if c == '’' { '\'' } else { c }).collect()
}

/// `text` without `start`, when it begins with it as whole words.
pub(crate) fn after<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let (have, want) = (plain(text), plain(start));
    if !have.starts_with(&want) || have.get(want.len()).is_some_and(|c| c.is_alphanumeric()) {
        return None;
    }
    let at = text.char_indices().nth(want.len()).map_or(text.len(), |(i, _)| i);
    Some(text[at..].trim_start_matches([' ', ':', ',']))
}

pub(crate) fn before<'a>(text: &'a str, end: &str) -> Option<&'a str> {
    let (have, want) = (plain(text), plain(end));
    let keep = have.len().checked_sub(want.len())?;
    if !have.ends_with(&want) || (keep > 0 && have[keep - 1].is_alphanumeric()) {
        return None;
    }
    let at = text.char_indices().nth(keep).map_or(text.len(), |(i, _)| i);
    Some(text[..at].trim_end())
}

pub(crate) fn first<'a>(text: &'a str, starts: &[&str]) -> Option<&'a str> {
    starts.iter().find_map(|s| after(text, s))
}

pub(crate) fn is(text: &str, any: &[&str]) -> bool {
    let t = plain(text);
    any.iter().any(|a| plain(a) == t)
}

const POLITE_START: [&str; 14] = [
    "hey homer",
    "ok homer",
    "homer",
    "please",
    "can you",
    "could you",
    "would you",
    "i want you to",
    "γεια σου όμηρε",
    "όμηρε",
    "παρακαλώ",
    "σε παρακαλώ",
    "μπορείς να",
    "θέλω να",
];
const POLITE_END: [&str; 6] = ["please", "for me", "thanks", "thank you", "παρακαλώ", "ευχαριστώ"];

pub(crate) fn without_politeness(text: &str) -> &str {
    let mut t = text.trim().trim_end_matches(['.', '!', ' ']);
    loop {
        let shorter = first(t, &POLITE_START)
            .or_else(|| POLITE_END.iter().find_map(|e| before(t, e)))
            .map(|s| s.trim_end_matches(','));
        match shorter {
            Some(s) if s.len() < t.len() => t = s,
            _ => return t,
        }
    }
}

/// A second thing to do: a plain request does one.
pub(crate) fn has_another_step(text: &str) -> bool {
    const JOINS: [&str; 6] = [" and ", " then ", ", ", " και ", " μετά ", " ύστερα "];
    const DO: [&str; 50] = [
        "then",
        "tell",
        "show",
        "open",
        "close",
        "send",
        "email",
        "write",
        "book",
        "buy",
        "order",
        "find",
        "read",
        "compare",
        "summarize",
        "summarise",
        "download",
        "install",
        "save",
        "give",
        "make",
        "create",
        "copy",
        "click",
        "play",
        "set",
        "turn",
        "search",
        "pick",
        "choose",
        "get",
        "put",
        "add",
        "remove",
        "check",
        "πες",
        "δειξε",
        "ανοιξε",
        "κλεισε",
        "στειλε",
        "γραψε",
        "βρες",
        "διαβασε",
        "κατεβασε",
        "αγορασε",
        "φτιαξε",
        "βαλε",
        "δωσε",
        "μετα",
        "αντιγραψε",
    ];
    let t: String = plain(text).into_iter().collect();
    JOINS.iter().any(|j| {
        let j: String = plain(j).into_iter().collect();
        t.match_indices(&j).any(|(i, _)| {
            let next = t[i + j.len()..].split(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
            DO.contains(&next)
        })
    })
}

/// "this", "it": something only the conversation or the screen can tell.
fn points_elsewhere(what: &str) -> bool {
    let words: Vec<String> =
        plain(what).split(|c| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.iter().collect()).collect();
    words.is_empty()
        || (words.len() <= 2
            && ["this", "it", "that", "these", "those", "them", "αυτο", "αυτα", "αυτη", "αυτον", "εκεινο"]
                .contains(&words[0].as_str()))
}

const BROWSERS: [&str; 5] = ["google chrome", "chrome", "firefox", "chromium", "brave"];

/// "cats in Firefox" is `("cats", Some("firefox"))`.
fn with_browser(text: &str) -> (&str, Option<&'static str>) {
    for b in BROWSERS {
        for with in ["in", "on", "with", "using", "στο", "στον", "με"] {
            if let Some(rest) = before(text, &format!("{with} {b}")) {
                return (rest, Some(b));
            }
        }
    }
    (text, None)
}

/// "example.com", "www.example.com/page" or a whole address.
fn address(text: &str) -> Option<String> {
    if text.chars().any(char::is_whitespace) {
        return None;
    }
    if text.starts_with("https://") || text.starts_with("http://") {
        return Some(text.to_owned());
    }
    let host = text.split(['/', '?', '#']).next()?;
    let labels: Vec<&str> = host.split('.').collect();
    let ending = labels.last()?;
    // "report.pdf" is a file.
    const FILES: [&str; 24] = [
        "pdf", "txt", "doc", "docx", "odt", "xls", "xlsx", "ods", "ppt", "pptx", "jpg", "jpeg", "png", "gif", "mp3",
        "mp4", "mkv", "zip", "gz", "csv", "md", "py", "rs", "html",
    ];
    let good = labels.len() >= 2
        && labels.iter().all(|l| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-'))
        && ending.len() >= 2
        && ending.chars().all(|c| c.is_ascii_alphabetic())
        && !FILES.contains(&ending.to_ascii_lowercase().as_str());
    good.then(|| format!("https://{text}"))
}

/// Sites people call by name.
fn site(name: &str) -> Option<&'static str> {
    const SITES: [(&str, &str); 22] = [
        ("youtube", "https://www.youtube.com"),
        ("google", "https://www.google.com"),
        ("gmail", "https://mail.google.com"),
        ("google maps", "https://maps.google.com"),
        ("google docs", "https://docs.google.com"),
        ("google drive", "https://drive.google.com"),
        ("google calendar", "https://calendar.google.com"),
        ("google translate", "https://translate.google.com"),
        ("facebook", "https://www.facebook.com"),
        ("instagram", "https://www.instagram.com"),
        ("twitter", "https://x.com"),
        ("reddit", "https://www.reddit.com"),
        ("wikipedia", "https://www.wikipedia.org"),
        ("netflix", "https://www.netflix.com"),
        ("whatsapp", "https://web.whatsapp.com"),
        ("whatsapp web", "https://web.whatsapp.com"),
        ("linkedin", "https://www.linkedin.com"),
        ("amazon", "https://www.amazon.com"),
        ("github", "https://github.com"),
        ("outlook", "https://outlook.live.com"),
        ("tiktok", "https://www.tiktok.com"),
        ("chatgpt", "https://chatgpt.com"),
    ];
    SITES.iter().find(|(n, _)| is(name, &[n])).map(|(_, url)| *url)
}

/// "search Google for x" and "search for x on Google": what is left to
/// search for, and where.
fn with_engine(text: &str) -> (std::borrow::Cow<'_, str>, Option<SearchEngine>) {
    for e in SearchEngine::ALL {
        for name in [e.id(), e.name(), "duck duck go"] {
            if SearchEngine::from_name(name) != Some(e) {
                continue;
            }
            for start in
                ["search {} for", "search on {} for", "search with {} for", "ψάξε στο {} για", "ψάξε με {} για"]
            {
                if let Some(rest) = after(text, &start.replace("{}", name)) {
                    return (format!("search for {rest}").into(), Some(e));
                }
            }
            // "in Brave" is the browser.
            for with in ["on", "with", "using", "στο", "με", "με το"] {
                if (e != SearchEngine::Brave || name != e.id())
                    && let Some(rest) = before(text, &format!("{with} {name}"))
                {
                    return (rest.into(), Some(e));
                }
            }
        }
    }
    let google = ["google", "γκούγκλαρε"].iter().any(|g| after(text, g).is_some());
    (text.into(), google.then_some(SearchEngine::Google))
}

/// "Use Google for searches", "change the search engine to Bing".
fn search_engine(text: &str) -> Option<Quick> {
    const SAID: &[&str] = &[
        "use @ for search",
        "use @ for searches",
        "use @ for searching",
        "use @ to search",
        "use @ to search the web",
        "use @ for web searches",
        "use @ as search engine",
        "use @ as my search engine",
        "use @ as the search engine",
        "use @ instead of duckduckgo",
        "always use @",
        "always search with @",
        "always search on @",
        "search with @",
        "search with @ from now on",
        "search on @ from now on",
        "use @ from now on",
        "switch to @",
        "switch search to @",
        "switch the search engine to @",
        "switch search engine to @",
        "switch my search engine to @",
        "change the search engine to @",
        "change search engine to @",
        "change my search engine to @",
        "set the search engine to @",
        "set my search engine to @",
        "make @ my search engine",
        "make @ the search engine",
        "αλλαξε τη μηχανη αναζητησησ σε @",
        "βαλε μηχανη αναζητησησ το @",
        "χρησιμοποιησε το @ για αναζητηση",
        "χρησιμοποιησε το @ για αναζητησεισ",
        "ψαχνε με το @",
    ];
    let said: String = plain(text).into_iter().collect();
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    SearchEngine::ALL.into_iter().find_map(|e| {
        let names = [e.name().to_lowercase(), e.id().to_owned(), "duck duck go".to_owned()];
        let named = |n: &&String| SearchEngine::from_name(n) == Some(e);
        let chosen = names.iter().filter(named).any(|n| SAID.iter().any(|s| s.replace('@', n) == said));
        // "Switch to Brave" is the browser.
        let sure = e != SearchEngine::Brave || said.contains("search");
        (chosen && sure).then(|| quick("set_search_engine", json!({ "engine": e.id() })))?
    })
}

/// Asked to know something ("look up the weather"), not to see a search:
/// Homer answers, if he can hold a conversation. Without a model these open
/// the browser, which is better than nothing.
pub(crate) fn is_a_question(text: &str, q: &Quick) -> bool {
    let t = without_politeness(text);
    q.tool == "search_in_browser"
        && q.input["browser"].is_null()
        && (is_weather(t.trim_end_matches(['?', ';', ' '])) || after(t, "look up").is_some())
}

fn web_search(text: &str) -> Option<Quick> {
    let (text, engine) = with_engine(text);
    let rest = first(
        &text,
        &[
            "search the web for",
            "search the internet for",
            "search online for",
            "search google for",
            "search on google for",
            "do a web search for",
            "google for",
            "google",
            "search for",
            "search up",
            "search this",
            "search",
            "look up",
            "ψάξε στο ίντερνετ για",
            "ψάξε στο διαδίκτυο για",
            "ψάξε στο google για",
            "ψάξε για",
            "ψάξε μου",
            "ψάξε",
            "αναζήτησε στο διαδίκτυο",
            "αναζήτησε",
            "αναζήτηση για",
            "αναζήτηση",
            "γκούγκλαρε",
        ],
    )?;
    // Places that are not the web.
    const ELSEWHERE: [&str; 26] = [
        "my",
        "in",
        "on",
        "inside",
        "through",
        "within",
        "file",
        "files",
        "folder",
        "folders",
        "document",
        "documents",
        "app",
        "apps",
        "agora",
        "settings",
        "email",
        "emails",
        "στα",
        "στο",
        "στον",
        "στην",
        "στισ",
        "αρχειο",
        "αρχεια",
        "μου",
    ];
    const ELSEWHERE_ENDS: [&str; 16] = [
        "in agora",
        "on my computer",
        "in my files",
        "in files",
        "in my documents",
        "in my email",
        "in settings",
        "on this page",
        "in this page",
        "in downloads",
        "on youtube",
        "on amazon",
        "on wikipedia",
        "στο agora",
        "στα αρχεία μου",
        "στον υπολογιστή μου",
    ];
    let (query, browser) = with_browser(rest);
    let query = query.trim().trim_matches(['"', '“', '”', '«', '»']).trim();
    let start: String = plain(query.split_whitespace().next().unwrap_or("")).into_iter().collect();
    if points_elsewhere(query)
        || ELSEWHERE.contains(&start.as_str())
        || ELSEWHERE_ENDS.iter().any(|e| before(query, e).is_some())
    {
        return None;
    }
    let mut input = json!({ "query": query });
    if let Some(b) = browser {
        input["browser"] = json!(b);
    }
    if let Some(e) = engine {
        input["engine"] = json!(e.id());
    }
    quick("search_in_browser", input)
}

fn open(text: &str) -> Option<Quick> {
    open_from(text, &crate::tools::has_app)
}

/// `has_app`: whether an app of that name is installed. It goes before a
/// site called the same (ChatGPT is both).
fn open_from(text: &str, has_app: &dyn Fn(&str) -> bool) -> Option<Quick> {
    let rest = first(
        text,
        &[
            "open up",
            "open",
            "launch",
            "start",
            "go to",
            "take me to",
            "switch to",
            "bring back",
            "bring up",
            "άνοιξε μου",
            "άνοιξε",
            "πήγαινε στο",
            "ξεκίνα",
        ],
    )?;
    let (what, browser) = with_browser(rest);
    let what = first(what, &["the", "my", "το", "τη", "την", "τον", "τα", "τις"]).unwrap_or(what);
    let what = before(what, "app").or_else(|| after(what, "εφαρμογή")).unwrap_or(what).trim();
    if points_elsewhere(what) || what.split_whitespace().count() > 5 {
        return None;
    }
    let by_name = || site(what).filter(|_| browser.is_some() || !has_app(what)).map(str::to_owned);
    if let Some(url) = address(what).or_else(by_name) {
        let mut input = json!({ "url": url });
        if let Some(b) = browser {
            input["browser"] = json!(b);
        }
        return quick("open_link", input);
    }
    if browser.is_some() {
        return None;
    }
    let what = if is(what, &["about", "about this pc", "σχετικά"]) {
        "About This Computer"
    } else if is(
        what,
        &["system settings", "preferences", "system preferences", "control panel", "ρυθμίσεις συστήματος"],
    ) {
        "Settings"
    } else {
        what
    };
    quick("open", json!({ "what": what }))
}

fn is_weather(text: &str) -> bool {
    const WEATHER: [&str; 11] = [
        "weather",
        "the weather",
        "what's the weather",
        "what is the weather",
        "what's the weather like",
        "how's the weather",
        "how is the weather",
        "what's the weather today",
        "will it rain",
        "τι καιρό κάνει",
        "ο καιρός",
    ];
    is(text, &WEATHER)
}

/// What is asked for in other words than "open": the updates, which version
/// this is, all the apps.
fn page(text: &str) -> Option<Quick> {
    if is_weather(text) {
        let query = if greek(text) { "καιρός" } else { "weather" };
        return quick("search_in_browser", json!({ "query": query }));
    }
    const PAGES: [(&str, &[&str]); 4] = [
        (
            "Text Editor",
            &[
                "take a note",
                "make a note",
                "write a note",
                "new note",
                "new document",
                "κράτα μια σημείωση",
                "γράψε μια σημείωση",
                "νέα σημείωση",
            ],
        ),
        (
            "Updates",
            &[
                "check for updates",
                "check for an update",
                "are there updates",
                "are there any updates",
                "any updates",
                "is there an update",
                "is there a new version",
                "am i up to date",
                "update the computer",
                "update my computer",
                "έλεγξε για ενημερώσεις",
                "υπάρχουν ενημερώσεις",
                "ενημέρωσε τον υπολογιστή",
            ],
        ),
        (
            "About This Computer",
            &[
                "what version is this",
                "which version is this",
                "what version do i have",
                "what version of iliada is this",
                "which version of iliada is this",
                "about this computer",
                "τι έκδοση είναι αυτή",
                "ποια έκδοση έχω",
                // The box to write in is there.
                "send feedback",
                "give feedback",
                "leave feedback",
                "report a problem",
                "report a bug",
                "στείλε σχόλια",
                "στείλε ένα σχόλιο",
                "ανέφερε ένα πρόβλημα",
            ],
        ),
        (
            "Applications",
            &[
                "show my apps",
                "show me my apps",
                "show all apps",
                "show me all apps",
                "show all my apps",
                "show applications",
                "δείξε τις εφαρμογές",
                "δείξε μου τις εφαρμογές",
            ],
        ),
    ];
    let (page, _) = PAGES.iter().find(|(_, said)| is(text, said))?;
    quick("open", json!({ "what": page }))
}

/// "sound settings", "show me the battery settings", "settings for sound",
/// "ρυθμίσεις ήχου", "άνοιξε τις ρυθμίσεις για τον ήχο".
fn settings_page(text: &str) -> Option<&str> {
    let text = first(text, &["show me", "show", "δείξε μου", "δείξε"]).unwrap_or(text);
    let text = first(text, &["the", "τις"]).unwrap_or(text);
    let page = before(text, "settings")
        .or_else(|| first(text, &["settings for", "settings of", "ρυθμίσεις για", "ρυθμίσεις"]))?;
    let page = first(page, &["the", "τον", "την", "τη", "το", "τις", "τα", "του", "της", "των"]).unwrap_or(page);
    // "change my settings", "what settings": something else is meant.
    let other =
        ["change", "reset", "restore", "my", "all", "what", "which", "your", "these", "those", "delete", "find"];
    let words = page.split_whitespace().count();
    ((1..=2).contains(&words) && !page.split_whitespace().any(|w| is(w, &other))).then_some(text)
}

fn close(text: &str) -> Option<Quick> {
    let what = first(text, &["close", "quit", "exit", "κλείσε", "τερμάτισε"])?;
    let what = first(what, &["the", "my", "το", "τη", "την", "τον", "τα", "τις"]).unwrap_or(what);
    let what = before(what, "app").or_else(|| before(what, "window")).unwrap_or(what).trim();
    let everything = ["everything", "tab"];
    // "all my tabs", "όλα τα φώτα": several things, not an app of that name.
    let several = first(what, &["all", "every", "both", "όλα", "όλες", "όλους", "κάθε"]).is_some();
    if several || points_elsewhere(what) || is(what, &everything) || what.split_whitespace().count() > 4 {
        return None;
    }
    quick("close_app", json!({ "app": what }))
}

/// "install Firefox". Removing one is asked for in fewer words.
fn install(text: &str) -> Option<Quick> {
    let (tool, what) = if let Some(w) = first(text, &["uninstall", "απεγκατάστησε"]) {
        ("remove_app", w)
    } else {
        ("install_app", first(text, &["install", "εγκατάστησε"])?)
    };
    let what = first(what, &["the", "το", "τη", "την", "τον"]).unwrap_or(what);
    let what = before(what, "app").or_else(|| after(what, "εφαρμογή")).unwrap_or(what).trim();
    const VAGUE: [&str; 9] = ["a", "an", "some", "something", "any", "all", "updates", "μια", "ένα"];
    let start = what.split_whitespace().next().unwrap_or("");
    if points_elsewhere(what) || is(start, &VAGUE) || is(what, &VAGUE) || what.split_whitespace().count() > 4 {
        return None;
    }
    quick(tool, json!({ "app": what }))
}

/// "40", "40%", "40 percent".
fn percent(text: &str) -> Option<u64> {
    let t = text.trim();
    let t = before(t, "percent").or_else(|| before(t, "τοις εκατό")).unwrap_or(t).trim_end_matches('%').trim();
    t.parse().ok().filter(|p| *p <= 100)
}

fn volume(text: &str) -> Option<Quick> {
    if is(text, &["mute", "mute the sound", "mute the volume", "mute sound", "σίγαση", "κλείσε τον ήχο"])
    {
        return quick("set_volume", json!({ "muted": true }));
    }
    if is(text, &["unmute", "unmute the sound", "unmute the volume", "unmute sound", "άνοιξε τον ήχο"]) {
        return quick("set_volume", json!({ "muted": false }));
    }
    const LOUDER: [&str; 9] = [
        "louder",
        "volume up",
        "turn it up",
        "turn up the volume",
        "turn the volume up",
        "raise the volume",
        "increase the volume",
        "πιο δυνατά",
        "δυνάμωσε τον ήχο",
    ];
    const QUIETER: [&str; 9] = [
        "quieter",
        "volume down",
        "turn it down",
        "turn down the volume",
        "turn the volume down",
        "lower the volume",
        "decrease the volume",
        "πιο σιγά",
        "χαμήλωσε τον ήχο",
    ];
    if is(text, &LOUDER) {
        return quick("set_volume", json!({ "change": 10 }));
    }
    if is(text, &QUIETER) {
        return quick("set_volume", json!({ "change": -10 }));
    }
    let rest = first(
        text,
        &[
            "set the volume to",
            "set volume to",
            "set the sound to",
            "turn the volume to",
            "change the volume to",
            "put the volume at",
            "volume to",
            "volume",
            "βάλε την ένταση στο",
            "βάλε τον ήχο στο",
            "ένταση στο",
            "ένταση",
            "ήχος στο",
        ],
    )?;
    // Asking for a level means wanting to hear it.
    quick("set_volume", json!({ "percent": percent(rest)?, "muted": false }))
}

fn appearance(text: &str) -> Option<Quick> {
    let rest = first(
        text,
        &["switch to", "turn on", "enable", "use", "change to", "go", "set", "βάλε", "άλλαξε σε", "ενεργοποίησε"],
    )
    .unwrap_or(text);
    let rest = after(rest, "the").unwrap_or(rest);
    const DARK: [&str; 11] = [
        "dark mode",
        "dark",
        "dark theme",
        "dark appearance",
        "σκούρο",
        "σκούρο θέμα",
        "σκοτεινό θέμα",
        "σκοτεινή λειτουργία",
        "σκούρα λειτουργία",
        "σκούρα εμφάνιση",
        "σκοτεινή εμφάνιση",
    ];
    const LIGHT: [&str; 10] = [
        "light mode",
        "light",
        "light theme",
        "light appearance",
        "ανοιχτό θέμα",
        "φωτεινό θέμα",
        "φωτεινή λειτουργία",
        "ανοιχτή λειτουργία",
        "φωτεινή εμφάνιση",
        "ανοιχτή εμφάνιση",
    ];
    if is(rest, &DARK) || is(text, &["turn off light mode", "disable light mode"]) {
        return quick("set_appearance", json!({ "dark": true }));
    }
    if is(rest, &LIGHT) || is(text, &["turn off dark mode", "disable dark mode"]) {
        return quick("set_appearance", json!({ "dark": false }));
    }
    None
}

/// "find printers" and "add a printer": Settings looks for them. It searched
/// for files with that name.
fn printers(text: &str) -> Option<Quick> {
    let what =
        first(text, &["find", "add", "set up", "connect", "look for", "βρες", "πρόσθεσε", "σύνδεσε", "ρύθμισε"])?;
    let what =
        first(what, &["a new", "a", "my", "the", "new", "έναν νέο", "έναν", "ένα", "τον", "τους"]).unwrap_or(what);
    is(what, &["printer", "printers", "εκτυπωτή", "εκτυπωτές"])
        .then(|| quick("open", json!({ "what": "Printers" })))
        .flatten()
}

/// "change my wallpaper": Settings shows the pictures to choose from.
fn wallpaper(text: &str) -> Option<Quick> {
    let what = first(text, &["change", "choose", "set", "pick", "άλλαξε", "διάλεξε"])?;
    let what = first(what, &["the", "my", "a new", "a", "την", "τη", "το", "μια νέα", "μια"]).unwrap_or(what);
    is(what, &["wallpaper", "background", "desktop background", "ταπετσαρία", "φόντο"])
        .then(|| quick("open", json!({ "what": "Wallpaper" })))
        .flatten()
}

fn do_not_disturb(text: &str) -> Option<Quick> {
    const NAMES: [&str; 5] = ["do not disturb", "don't disturb", "dnd", "do not disturb mode", "μην ενοχλείτε"];
    let named = |t: &str| is(after(t, "το").unwrap_or(t), &NAMES);
    if named(text) {
        return quick("set_do_not_disturb", json!({ "on": true }));
    }
    let on = first(text, &["turn on", "enable", "switch on", "ενεργοποίησε", "άνοιξε"]).is_some_and(named)
        || before(text, "on").is_some_and(|t| named(after(t, "turn").unwrap_or(t)));
    let off = first(text, &["turn off", "disable", "switch off", "απενεργοποίησε", "κλείσε"]).is_some_and(named)
        || before(text, "off").is_some_and(|t| named(after(t, "turn").unwrap_or(t)));
    match (on, off) {
        (true, _) => quick("set_do_not_disturb", json!({ "on": true })),
        (_, true) => quick("set_do_not_disturb", json!({ "on": false })),
        _ => None,
    }
}

/// "clear my notifications".
fn clears_notifications(text: &str) -> Option<Quick> {
    let what = first(text, &["clear", "dismiss", "delete", "remove", "καθάρισε", "σβήσε", "διάγραψε"])?;
    let what = first(what, &["all my", "all the", "all", "my", "the", "όλες τις", "τις"]).unwrap_or(what);
    is(what, &["notifications", "notices", "ειδοποιήσεις", "ειδοποιήσεις μου"])
        .then(|| quick("clear_notifications", json!({})))
        .flatten()
}

/// "turn on Wi-Fi", "bluetooth off".
fn switches(text: &str) -> Option<Quick> {
    const ON: [&str; 6] = ["turn on", "switch on", "enable", "ενεργοποίησε", "άνοιξε", "άναψε"];
    const OFF: [&str; 6] = ["turn off", "switch off", "disable", "απενεργοποίησε", "κλείσε", "σβήσε"];
    let of = |t: &str| {
        let t = first(t, &["the", "my", "το"]).unwrap_or(t);
        if is(t, &["wifi", "wi-fi", "wi fi", "wireless"]) {
            Some("set_wifi")
        } else if is(t, &["bluetooth"]) {
            Some("set_bluetooth")
        } else {
            None
        }
    };
    let last = |end: &str| before(text, end).map(|t| first(t, &["turn", "switch"]).unwrap_or(t));
    let (tool, on) = if let Some(t) = first(text, &ON).and_then(of).or_else(|| last("on").and_then(of)) {
        (t, true)
    } else {
        (first(text, &OFF).and_then(of).or_else(|| last("off").and_then(of))?, false)
    };
    quick(tool, json!({ "on": on }))
}

fn brightness(text: &str) -> Option<Quick> {
    const UP: [&str; 12] = [
        "brighter",
        "increase brightness",
        "raise brightness",
        "αύξησε τη φωτεινότητα",
        "brightness up",
        "turn up the brightness",
        "turn the brightness up",
        "increase the brightness",
        "raise the brightness",
        "make the screen brighter",
        "πιο φωτεινά",
        "δυνάμωσε τη φωτεινότητα",
    ];
    const DOWN: [&str; 14] = [
        "dimmer",
        "decrease brightness",
        "lower brightness",
        "reduce brightness",
        "μείωσε τη φωτεινότητα",
        "brightness down",
        "turn down the brightness",
        "turn the brightness down",
        "decrease the brightness",
        "lower the brightness",
        "make the screen darker",
        "dim the screen",
        "λιγότερο φωτεινά",
        "χαμήλωσε τη φωτεινότητα",
    ];
    if is(text, &UP) {
        return quick("set_brightness", json!({ "change": 10 }));
    }
    if is(text, &DOWN) {
        return quick("set_brightness", json!({ "change": -10 }));
    }
    let rest = first(
        text,
        &[
            "set the brightness to",
            "set brightness to",
            "turn the brightness to",
            "change the brightness to",
            "brightness to",
            "brightness",
            "βάλε τη φωτεινότητα στο",
            "φωτεινότητα στο",
            "φωτεινότητα",
        ],
    )?;
    quick("set_brightness", json!({ "percent": percent(rest)?.max(1) }))
}

pub(crate) fn media(text: &str) -> Option<Quick> {
    let bare = first(text, &["the", "this", "τη", "το"]).unwrap_or(text);
    let what = [
        ("pause", &["pause", "pause the music", "pause the video", "pause music", "stop the music", "παύση"][..]),
        (
            "play",
            &["play", "resume", "resume the music", "play the music", "play music", "αναπαραγωγή", "συνέχισε", "παίξε"],
        ),
        ("next", &["next song", "next track", "skip", "skip this song", "skip the song", "επόμενο τραγούδι"]),
        ("previous", &["previous song", "previous track", "last song", "προηγούμενο τραγούδι"]),
    ]
    .into_iter()
    .find_map(|(what, said)| (is(text, said) || is(bare, said)).then_some(what))?;
    quick("media", json!({ "do": what }))
}

fn session(text: &str) -> Option<Quick> {
    const LOCK: [&str; 7] = [
        "lock",
        "lock the screen",
        "lock screen",
        "lock the computer",
        "lock my computer",
        "κλείδωσε",
        "κλείδωσε την οθόνη",
    ];
    const SLEEP: [&str; 7] = [
        "sleep",
        "go to sleep",
        "put the computer to sleep",
        "put this computer to sleep",
        "suspend",
        "αναστολή",
        "κοιμήσου",
    ];
    const RESTART: [&str; 8] = [
        "restart",
        "reboot",
        "restart the computer",
        "restart my computer",
        "reboot the computer",
        "restart this computer",
        "επανεκκίνηση",
        "κάνε επανεκκίνηση",
    ];
    const OFF: [&str; 9] = [
        "shut down",
        "shutdown",
        "power off",
        "shut down the computer",
        "turn off the computer",
        "turn off my computer",
        "turn the computer off",
        "τερματισμός",
        "κλείσε τον υπολογιστή",
    ];
    const OUT: [&str; 5] = ["log out", "sign out", "log me out", "αποσύνδεση", "αποσύνδεσέ με"];
    let what = [("lock", &LOCK[..]), ("sleep", &SLEEP), ("restart", &RESTART), ("shut_down", &OFF), ("log_out", &OUT)]
        .into_iter()
        .find_map(|(what, said)| is(text, said).then_some(what))?;
    quick("session", json!({ "do": what }))
}

/// How a request may end.
const ENDS: [char; 5] = ['.', '!', '?', ';', ' '];

/// Only the person empties the Trash: Homer brings them to it.
fn empties_trash(text: &str) -> bool {
    let what = first(without_politeness(text).trim_end_matches(ENDS), &["empty", "άδειασε"]);
    let trash = ["trash", "trash bin", "trash can", "bin", "recycle bin", "απορρίμματα", "κάδο", "κάδο απορριμμάτων"];
    what.is_some_and(|w| is(first(w, &["the", "my", "τα", "τον"]).unwrap_or(w), &trash))
}

/// "Make the text bigger": Displays has the size of everything.
fn size_of_everything(text: &str) -> bool {
    const SAID: [&str; 11] = [
        "increase the text size",
        "decrease the text size",
        "reset the text size",
        "μεγάλωσε τα γράμματα",
        "μίκρυνε τα γράμματα",
        "κάνε τα γράμματα μεγαλύτερα",
        "κάνε τα γράμματα μικρότερα",
        "κάνε τα γράμματα κανονικά",
        "κάνε πιο μεγάλα τα γράμματα",
        "κάνε πιο μικρά τα γράμματα",
        "τα γράμματα είναι μικρά",
    ];
    const WHAT: [&str; 6] = ["the text", "text", "the letters", "everything", "the text size", "the font"];
    const SIZES: [&str; 6] = ["bigger", "larger", "smaller", "normal", "normal again", "normal size"];
    let text = without_politeness(text).trim_end_matches(ENDS);
    let made = WHAT.iter().any(|what| {
        SIZES.iter().any(|size| is(text, &[&format!("make {what} {size}"), &format!("{size} {what}")]))
            || ["big", "small"].iter().any(|size| is(text, &[&format!("{what} is too {size}")]))
    });
    made || is(text, &SAID)
}

fn screenshot(text: &str) -> Option<Quick> {
    const SAID: [&str; 9] = [
        "screenshot",
        "take a screenshot",
        "take screenshot",
        "make a screenshot",
        "screenshot this",
        "take a picture of the screen",
        "στιγμιότυπο",
        "στιγμιότυπο οθόνης",
        "βγάλε στιγμιότυπο οθόνης",
    ];
    // They choose what is in it, so Homer's own window need not be.
    if is(text, &SAID) { quick("take_screenshot", json!({ "choose": true })) } else { None }
}

/// "close all windows", "minimize everything", "show the desktop".
fn all_windows(text: &str) -> Option<Quick> {
    const ALL: [&str; 20] = [
        "everything",
        "all",
        "all windows",
        "all the windows",
        "all my windows",
        "all open windows",
        "every window",
        "all apps",
        "all the apps",
        "all my apps",
        "all open apps",
        "every app",
        "όλα",
        "τα όλα",
        "όλα τα παράθυρα",
        "τα παράθυρα",
        "όλα τα ανοιχτά παράθυρα",
        "όλες τις εφαρμογές",
        "τις εφαρμογές",
        "όλες τις ανοιχτές εφαρμογές",
    ];
    const DESKTOP: [&str; 9] = [
        "show desktop",
        "show the desktop",
        "show my desktop",
        "show me the desktop",
        "go to the desktop",
        "δείξε την επιφάνεια εργασίας",
        "δείξε μου την επιφάνεια εργασίας",
        "εμφάνισε την επιφάνεια εργασίας",
        "εμφάνιση επιφάνειας εργασίας",
    ];
    if is(text, &DESKTOP) {
        return quick("all_windows", json!({ "do": "minimize" }));
    }
    let (what, rest) = [
        ("close", &["close", "quit", "κλείσε"][..]),
        ("minimize", &["minimize", "minimise", "hide", "ελαχιστοποίησε", "κρύψε"]),
    ]
    .into_iter()
    .find_map(|(what, said)| Some((what, first(text, said)?)))?;
    is(rest.trim(), &ALL).then(|| quick("all_windows", json!({ "do": what })))?
}

/// "minimize Files", "full screen", "maximize this window".
fn window(text: &str) -> Option<Quick> {
    if is(text, &["exit full screen", "leave full screen", "exit fullscreen", "έξοδος από πλήρη οθόνη"])
    {
        return quick("change_window", json!({ "do": "restore" }));
    }
    if is(text, &["full screen", "fullscreen", "go full screen", "make it full screen", "πλήρης οθόνη"]) {
        return quick("change_window", json!({ "do": "full_screen" }));
    }
    let (what, rest) = [
        ("minimize", &["minimize", "minimise", "ελαχιστοποίησε"][..]),
        ("maximize", &["maximize", "maximise", "μεγιστοποίησε"]),
        ("restore", &["unmaximize", "unmaximise"]),
    ]
    .into_iter()
    .find_map(|(what, said)| Some((what, first(text, said)?)))?;
    let rest = rest.trim();
    if rest.is_empty() || is(rest, &["it", "this", "this window", "the window", "window", "αυτό", "το παράθυρο"])
    {
        return quick("change_window", json!({ "do": what }));
    }
    let app = first(rest, &["the", "my", "το", "τη", "την", "τον", "τα", "τις"]).unwrap_or(rest);
    let app = before(app, "app").or_else(|| before(app, "window")).unwrap_or(app).trim();
    if is(app, &["everything", "all", "all windows", "όλα"]) || app.split_whitespace().count() > 4 {
        return None;
    }
    quick("change_window", json!({ "do": what, "app": app }))
}

/// What to do at once for `text`, if it is a plain request.
pub fn parse(text: &str) -> Option<Quick> {
    if text.trim().lines().count() != 1 || text.chars().count() > 200 {
        return None;
    }
    let t = without_politeness(text);
    let asked = t.trim_end_matches(['?', ';', ' ']);
    if let Some(q) = printers(asked).or_else(|| page(asked)) {
        return Some(q);
    }
    // These are questions, and the answer is on this computer.
    if let Some(q) = crate::lookups::parse(t.trim_end_matches(['?', ';', ' '])) {
        return Some(q);
    }
    // A question wants an answer, unless it was "can you open Files?".
    let t = match t.strip_suffix('?') {
        Some(asked) if t.len() < text.trim().len() => asked.trim_end(),
        Some(_) => return None,
        None => t,
    };
    if t.is_empty() || has_another_step(t) {
        return None;
    }
    if empties_trash(t) {
        return quick("open", json!({ "what": "Trash" }));
    }
    if size_of_everything(t) {
        return quick("open", json!({ "what": "Displays" }));
    }
    volume(t)
        .or_else(|| do_not_disturb(t))
        .or_else(|| clears_notifications(t))
        .or_else(|| appearance(t))
        .or_else(|| switches(t))
        .or_else(|| brightness(t))
        .or_else(|| media(t))
        .or_else(|| session(t))
        .or_else(|| screenshot(t))
        .or_else(|| all_windows(t))
        .or_else(|| window(t))
        .or_else(|| search_engine(t))
        .or_else(|| web_search(t))
        .or_else(|| wallpaper(t))
        .or_else(|| open(t))
        .or_else(|| close(t))
        .or_else(|| install(t))
        .or_else(|| quick("open", json!({ "what": settings_page(t)? })))
}

/// Whether the request is in Greek: by its first word, as names and apps in
/// it may be in the other letters ("what is Μαρία's number").
pub fn greek(text: &str) -> bool {
    let first = without_politeness(text).chars().find(|c| c.is_alphabetic());
    first.is_some_and(|c| matches!(plain(&c.to_string())[..], ['α'..='ω']))
}

/// What Homer says once it is done, in the language he was asked in.
/// `result` is the tool's answer.
pub fn answer(asked: &str, q: &Quick, result: &Value) -> String {
    let el = greek(asked);
    let say = |en: String, gr: String| if el { gr } else { en };
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    match q.tool {
        t if crate::lookups::is_one(t) => crate::lookups::answer(el, q, result),
        "search_in_browser" | "open_link" if !result["no_browser"].is_null() => say(
            "There is no browser yet. Pick one in agora, then ask me again.".into(),
            "Δεν υπάρχει ακόμα πρόγραμμα περιήγησης. Διάλεξε ένα στην Αγορά και ζήτησέ το μου ξανά.".into(),
        ),
        "search_in_browser" => {
            let x = text(&q.input["query"]);
            say(format!("Searching the web for “{x}”."), format!("Αναζήτηση στο διαδίκτυο για «{x}».",))
        }
        "set_search_engine" => {
            let x = text(&result["searches_with"]);
            say(format!("Searches use {x} now."), format!("Οι αναζητήσεις γίνονται πλέον με {x}."))
        }
        "open_link" => {
            let x = text(&q.input["url"]);
            let x = x.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
            say(format!("Opening {x}."), format!("Ανοίγω το {x}."))
        }
        "open" if empties_trash(asked) => say(
            "Here is the Trash. Empty it with the button at the top: that cannot be undone.".into(),
            "Ορίστε τα Απορρίμματα. Αδειάστε τα με το κουμπί επάνω: αυτό δεν αναιρείται.".into(),
        ),
        "open" if size_of_everything(asked) => say(
            "Choose the size of everything here: a larger scale makes it bigger, a smaller one smaller.".into(),
            "Επιλέξτε εδώ το μέγεθος όλων: μεγαλύτερη κλίμακα τα μεγαλώνει, μικρότερη τα μικραίνει.".into(),
        ),
        "open" => {
            let x = text(&result["opened"]);
            say(format!("Opening {x}."), format!("Ανοίγω: {x}."))
        }
        "close_app" => {
            let x = text(&result["closed"]);
            say(format!("Closing {x}."), format!("Κλείνω: {x}."))
        }
        "install_app" => {
            let x = text(&result["installed"]);
            say(format!("{x} is installed."), format!("Εγκαταστάθηκε: {x}."))
        }
        "remove_app" => {
            let x = text(&result["removed"]);
            say(format!("{x} is in the Trash."), format!("Στα Απορρίμματα: {x}."))
        }
        "set_volume" => match (result["muted"].as_bool(), result["volume_percent"].as_u64()) {
            (Some(true), _) => say("The sound is off.".into(), "Ο ήχος είναι κλειστός.".into()),
            (_, Some(p)) => say(format!("The volume is at {p}%."), format!("Η ένταση είναι στο {p}%.")),
            _ => say("Done.".into(), "Έγινε.".into()),
        },
        "set_appearance" if q.input["dark"] == true => say("Dark it is.".into(), "Σκούρα εμφάνιση.".into()),
        "set_appearance" => say("Light it is.".into(), "Ανοιχτόχρωμη εμφάνιση.".into()),
        "set_do_not_disturb" if q.input["on"] == true => {
            say("Do Not Disturb is on.".into(), "Το «Μην ενοχλείτε» είναι ενεργό.".into())
        }
        "set_do_not_disturb" => say("Do Not Disturb is off.".into(), "Το «Μην ενοχλείτε» είναι ανενεργό.".into()),
        "clear_notifications" => match result["cleared"].as_u64() {
            Some(0) => say("There are no notifications.".into(), "Δεν υπάρχουν ειδοποιήσεις.".into()),
            _ => say("The notifications are cleared.".into(), "Οι ειδοποιήσεις καθαρίστηκαν.".into()),
        },
        "set_wifi" | "set_bluetooth" => {
            let x = match q.tool {
                "set_wifi" => "Wi-Fi",
                _ if el => "Μπλουτούθ",
                _ => "Bluetooth",
            };
            if q.input["on"] == true {
                say(format!("{x} is on."), format!("Το {x} είναι ενεργό."))
            } else {
                say(format!("{x} is off."), format!("Το {x} είναι ανενεργό."))
            }
        }
        "set_brightness" => {
            let p = &result["brightness_percent"];
            say(format!("The brightness is at {p}%."), format!("Η φωτεινότητα είναι στο {p}%."))
        }
        "session" => match q.input["do"].as_str() {
            Some("lock") => say("Locking the screen.".into(), "Κλειδώνω την οθόνη.".into()),
            Some("sleep") => say("Good night.".into(), "Καληνύχτα.".into()),
            _ => say("Please confirm on the screen.".into(), "Επιβεβαιώστε το στην οθόνη.".into()),
        },
        "all_windows" => match (q.input["do"].as_str(), result["windows"].as_u64()) {
            (_, Some(0)) => say("No window is open.".into(), "Δεν υπάρχει ανοιχτό παράθυρο.".into()),
            (Some("close"), _) => say("Closing every window.".into(), "Κλείνω όλα τα παράθυρα.".into()),
            _ => say("Here is the desktop.".into(), "Ορίστε η επιφάνεια εργασίας.".into()),
        },
        "take_screenshot" => say("Choose what to capture.".into(), "Επιλέξτε τι θα περιέχει το στιγμιότυπο.".into()),
        _ => say("Done.".into(), "Έγινε.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn does(text: &str) -> Option<(&'static str, Value)> {
        parse(text).map(|q| (q.tool, q.input))
    }

    #[test]
    fn a_settings_page_needs_no_verb() {
        for (said, page) in [
            ("sound settings", "sound settings"),
            ("Show me the battery settings please", "battery settings"),
            ("ρυθμίσεις ήχου", "ρυθμίσεις ήχου"),
            ("settings for sound", "settings for sound"),
            ("show me the settings for the battery", "settings for the battery"),
            ("ρυθμίσεις για τον ήχο", "ρυθμίσεις για τον ήχο"),
        ] {
            let q = parse(said).unwrap();
            assert_eq!((q.tool, q.input), ("open", json!({ "what": page })), "{said}");
        }
        for said in ["change my settings", "what settings are there", "reset sound settings"] {
            assert!(parse(said).is_none_or(|q| q.tool != "open"), "{said}");
        }
    }

    #[test]
    fn an_app_goes_before_the_site_of_the_same_name() {
        let opened = |said: &str, has: bool| open_from(said, &|_| has).map(|q| (q.tool, q.input));
        assert_eq!(opened("open ChatGPT", true), Some(("open", json!({ "what": "ChatGPT" }))));
        for (said, has) in [("open ChatGPT", false), ("open chatgpt.com", true), ("open chatgpt in firefox", true)] {
            assert_eq!(opened(said, has).map(|q| q.0), Some("open_link"), "{said}");
        }
    }

    #[test]
    fn searches_the_web_at_once() {
        for (said, query) in [
            ("Search for rust iced", "rust iced"),
            ("search this: best pizza in Athens", "best pizza in Athens"),
            ("Hey Homer, please search the web for cats and dogs.", "cats and dogs"),
            ("Can you look up the weather in Patra?", "the weather in Patra"),
            ("Ψάξε για συνταγές μουσακά", "συνταγές μουσακά"),
            ("αναζήτησε «Ιλιάδα»", "Ιλιάδα"),
        ] {
            assert_eq!(does(said), Some(("search_in_browser", json!({ "query": query }))), "{said}");
        }
        assert_eq!(
            does("search for trains in Firefox"),
            Some(("search_in_browser", json!({ "query": "trains", "browser": "firefox" })))
        );
    }

    #[test]
    fn only_a_search_is_for_the_browser() {
        let question = |said: &str| is_a_question(said, &parse(said).unwrap());
        for said in ["What's the weather like?", "τι καιρό κάνει;", "Can you look up the weather in Patra?"]
        {
            assert!(question(said), "{said}");
        }
        for said in ["search for rust iced", "google cats", "Ψάξε για συνταγές μουσακά", "look up trains in Firefox"]
        {
            assert!(!question(said), "{said}");
        }
    }

    #[test]
    fn opens_sites_apps_and_settings_at_once() {
        assert_eq!(does("open youtube.com"), Some(("open_link", json!({ "url": "https://youtube.com" }))));
        assert_eq!(does("go to YouTube"), Some(("open_link", json!({ "url": "https://www.youtube.com" }))));
        assert_eq!(
            does("open https://example.com/a?b=c in chrome"),
            Some(("open_link", json!({ "url": "https://example.com/a?b=c", "browser": "chrome" })))
        );
        assert_eq!(does("Open Files"), Some(("open", json!({ "what": "Files" }))));
        assert_eq!(does("open the Calculator app"), Some(("open", json!({ "what": "Calculator" }))));
        assert_eq!(does("άνοιξε τα Αρχεία"), Some(("open", json!({ "what": "Αρχεία" }))));
        for said in ["find printers", "Add a printer", "set up my printer", "βρες εκτυπωτες", "πρόσθεσε έναν εκτυπωτή"]
        {
            assert_eq!(does(said), Some(("open", json!({ "what": "Printers" }))), "{said}");
        }
        for (said, what) in [
            ("check for updates", "Updates"),
            ("Are there any updates?", "Updates"),
            ("what version is this?", "About This Computer"),
            ("open about", "About This Computer"),
            ("please send feedback", "About This Computer"),
            ("στείλε σχόλια", "About This Computer"),
            ("take a note", "Text Editor"),
            ("νεα σημείωση", "Text Editor"),
            ("is there an update?", "Updates"),
            ("open system settings", "Settings"),
            ("show my apps", "Applications"),
            ("δείξε μου τις εφαρμογες", "Applications"),
            ("switch to Files", "Files"),
            ("bring back Files", "Files"),
        ] {
            assert_eq!(does(said), Some(("open", json!({ "what": what }))), "{said}");
        }
        for said in ["change my wallpaper", "Change the wallpaper", "άλλαξε την ταπετσαρια", "choose a new background"]
        {
            assert_eq!(does(said), Some(("open", json!({ "what": "Wallpaper" }))), "{said}");
        }
        for (said, query) in [("What's the weather like?", "weather"), ("τι καιρό κάνει;", "καιρός")]
        {
            assert_eq!(does(said), Some(("search_in_browser", json!({ "query": query }))), "{said}");
        }
        // Which picture is for Homer to find.
        assert_eq!(does("change the wallpaper to a mountain"), None);
        assert_eq!(does("find the printer manual").map(|d| d.0), Some("find_file"));
        // A file is not a site.
        assert_eq!(does("open report.pdf"), Some(("open", json!({ "what": "report.pdf" }))));
        assert_eq!(does("close Sudoku"), Some(("close_app", json!({ "app": "Sudoku" }))));
        assert_eq!(does("κλείσε το Sudoku"), Some(("close_app", json!({ "app": "Sudoku" }))));
    }

    #[test]
    fn changes_the_desktop_at_once() {
        for (said, tool, input) in [
            ("volume 40", "set_volume", json!({ "percent": 40, "muted": false })),
            ("Set the volume to 40%", "set_volume", json!({ "percent": 40, "muted": false })),
            ("βάλε την ένταση στο 30", "set_volume", json!({ "percent": 30, "muted": false })),
            ("mute", "set_volume", json!({ "muted": true })),
            ("κλείσε τον ήχο", "set_volume", json!({ "muted": true })),
            ("turn it up please", "set_volume", json!({ "change": 10 })),
            ("dark mode", "set_appearance", json!({ "dark": true })),
            ("switch to light mode", "set_appearance", json!({ "dark": false })),
            ("turn off dark mode", "set_appearance", json!({ "dark": false })),
            ("βάλε σκούρο θέμα", "set_appearance", json!({ "dark": true })),
            ("φωτεινη εμφανιση", "set_appearance", json!({ "dark": false })),
            ("βάλε σκούρα εμφάνιση", "set_appearance", json!({ "dark": true })),
            ("turn on do not disturb", "set_do_not_disturb", json!({ "on": true })),
            ("clear my notifications", "clear_notifications", json!({})),
            ("καθάρισε τις ειδοποιήσεις", "clear_notifications", json!({})),
            ("increase brightness", "set_brightness", json!({ "change": 10 })),
            ("μείωσε τη φωτεινότητα", "set_brightness", json!({ "change": -10 })),
            ("turn do not disturb off", "set_do_not_disturb", json!({ "on": false })),
            ("απενεργοποίησε το μην ενοχλείτε", "set_do_not_disturb", json!({ "on": false })),
        ] {
            assert_eq!(does(said), Some((tool, input)), "{said}");
        }
    }

    #[test]
    fn switches_windows_and_music_at_once() {
        for (said, tool, input) in [
            ("turn off wifi", "set_wifi", json!({ "on": false })),
            ("Turn the Wi-Fi on", "set_wifi", json!({ "on": true })),
            ("wifi off", "set_wifi", json!({ "on": false })),
            ("κλείσε το bluetooth", "set_bluetooth", json!({ "on": false })),
            ("enable Bluetooth please", "set_bluetooth", json!({ "on": true })),
            ("brightness 70%", "set_brightness", json!({ "percent": 70 })),
            ("set the brightness to 0", "set_brightness", json!({ "percent": 1 })),
            ("make the screen brighter", "set_brightness", json!({ "change": 10 })),
            ("pause", "media", json!({ "do": "pause" })),
            ("next song", "media", json!({ "do": "next" })),
            ("lock the screen", "session", json!({ "do": "lock" })),
            ("restart", "session", json!({ "do": "restart" })),
            ("κλείσε τον υπολογιστή", "session", json!({ "do": "shut_down" })),
            ("take a screenshot", "take_screenshot", json!({ "choose": true })),
            ("minimize this window", "change_window", json!({ "do": "minimize" })),
            ("minimise the Files window", "change_window", json!({ "do": "minimize", "app": "Files" })),
            ("full screen", "change_window", json!({ "do": "full_screen" })),
            ("exit full screen", "change_window", json!({ "do": "restore" })),
            ("close all windows", "all_windows", json!({ "do": "close" })),
            ("Close everything", "all_windows", json!({ "do": "close" })),
            ("κλείσε όλα τα παράθυρα", "all_windows", json!({ "do": "close" })),
            ("show the desktop", "all_windows", json!({ "do": "minimize" })),
            ("Minimize everything", "all_windows", json!({ "do": "minimize" })),
            ("Δείξε μου την επιφάνεια εργασίας", "all_windows", json!({ "do": "minimize" })),
            ("install Firefox", "install_app", json!({ "app": "Firefox" })),
            ("uninstall Sudoku", "remove_app", json!({ "app": "Sudoku" })),
            // What Homer's window suggests in Greek.
            ("Άλλαξε σε σκοτεινή λειτουργία", "set_appearance", json!({ "dark": true })),
            ("Άλλαξε σε φωτεινή λειτουργία", "set_appearance", json!({ "dark": false })),
            ("Switch to light mode", "set_appearance", json!({ "dark": false })),
            ("Εγκατάστησε το Firefox", "install_app", json!({ "app": "Firefox" })),
            ("Βάλε την ένταση στο 40%", "set_volume", json!({ "percent": 40, "muted": false })),
        ] {
            assert_eq!(does(said), Some((tool, input)), "{said}");
        }
    }

    #[test]
    fn anything_else_goes_to_the_model() {
        for said in [
            "",
            "hello",
            "search this",
            "search it",
            "open it",
            "close this window",
            "close all my tabs",
            "κλείσε όλα τα φώτα",
            "hide my files",
            "search my files for the contract",
            "search in agora for a game",
            "search for a video editor in agora",
            "ψάξε στα αρχεία μου",
            "search for flights to Rome and book the cheapest",
            "search for flights, then email them to Maria",
            "open Files and delete the old photos",
            "άνοιξε το Firefox και γράψε ένα email",
            "volume 400",
            "brightness 400",
            "play something by Bach",
            "turn off the lights",
            "restart the router",
            "lock the front door",
            "install a video editor",
            "install updates",
            "how do I open Files?",
            "what is dark mode?",
            "open the document I was working on yesterday evening",
            "researching cats",
            "opening hours of the museum",
            "search for cats\nand write a poem",
        ] {
            assert_eq!(does(said), None, "{said}");
        }
    }

    #[test]
    fn a_search_becomes_one_safe_address() {
        for (said, engine) in [
            ("use Google for searches", "google"),
            ("Switch to Google", "google"),
            ("Change the search engine to Duck Duck Go please", "duckduckgo"),
            ("always use bing", "bing"),
            ("use brave search for searching", "brave"),
            ("Άλλαξε τη μηχανή αναζήτησης σε Google", "google"),
        ] {
            assert_eq!(does(said), Some(("set_search_engine", json!({ "engine": engine }))), "{said}");
        }
        assert!(does("switch to brave").is_none_or(|(tool, _)| tool != "set_search_engine"), "the browser");
        for (said, query, engine) in [
            ("search google for olive trees", "olive trees", "google"),
            ("search for olive trees on Bing", "olive trees", "bing"),
            ("google how tall is Olympus", "how tall is Olympus", "google"),
            ("Ψάξε στο Google για ελιές", "ελιές", "google"),
        ] {
            let input = json!({ "query": query, "engine": engine });
            assert_eq!(does(said), Some(("search_in_browser", input)), "{said}");
        }
    }

    #[test]
    fn emptying_the_trash_is_left_to_the_person() {
        for said in
            ["empty the trash", "Empty my trash bin.", "can you empty the recycle bin?", "άδειασε τα απορρίμματα"]
        {
            let q = parse(said).unwrap_or_else(|| panic!("{said}"));
            assert_eq!((q.tool, &q.input["what"]), ("open", &json!("Trash")), "{said}");
            assert_ne!(answer(said, &q, &json!({ "opened": "Trash" })), "Opening Trash.", "it says what to do there");
        }
        assert!(parse("empty the dishwasher").is_none());
        assert_eq!(does("make the text bigger"), Some(("open", json!({ "what": "Displays" }))));
        assert_eq!(does("τα γράμματα είναι μικρά"), Some(("open", json!({ "what": "Displays" }))));
        for said in ["make the text normal", "Make everything smaller.", "the text is too big", "μίκρυνε τα γράμματα"]
        {
            assert_eq!(does(said), Some(("open", json!({ "what": "Displays" }))), "{said}");
        }
        for (said, way) in [("make the text smaller", "smaller"), ("μίκρυνε τα γράμματα", "μικρότερη")]
        {
            let told = answer(said, &parse(said).unwrap(), &json!({ "opened": "Displays" }));
            assert!(told.contains(way), "{said}: {told}");
        }
    }

    #[test]
    fn answers_in_the_language_of_the_request() {
        let q = parse("open files").unwrap();
        assert_eq!(answer("open files", &q, &json!({ "opened": "Files" })), "Opening Files.");
        // Without a browser he does not say he is searching.
        let search = parse("search for cats").unwrap();
        let none = json!({ "no_browser": "agora opened" });
        assert!(answer("search for cats", &search, &none).contains("no browser"));
        assert!(answer("ψάξε για γάτες", &search, &none).contains("Αγορά"));
        assert_eq!(answer("άνοιξε τα αρχεία", &q, &json!({ "opened": "Αρχεία" })), "Ανοίγω: Αρχεία.");
        for (text, el) in [
            ("what is Μαρία's number", false),
            ("Homer, κλείσε το Google Chrome", true),
            ("Ώρα;", true),
            ("open Αρχεία", false),
            ("", false),
        ] {
            assert_eq!(greek(text), el, "{text}");
        }
        let q = parse("mute").unwrap();
        assert_eq!(answer("mute", &q, &json!({ "muted": true, "volume_percent": 40 })), "The sound is off.");
        let on = "άνοιξε το bluetooth";
        assert_eq!(answer(on, &parse(on).unwrap(), &json!({})), "Το Μπλουτούθ είναι ενεργό.");
        let all = "κλείσε όλα τα παράθυρα";
        assert_eq!(answer(all, &parse(all).unwrap(), &json!({ "windows": 2 })), "Κλείνω όλα τα παράθυρα.");
        assert_eq!(answer(all, &parse(all).unwrap(), &json!({ "windows": 0 })), "Δεν υπάρχει ανοιχτό παράθυρο.");
        let dark = "σκούρα εμφάνιση";
        assert_eq!(answer(dark, &parse(dark).unwrap(), &json!({})), "Σκούρα εμφάνιση.");
    }
}
