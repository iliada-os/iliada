//! The language of this session, for the few words that are not in a
//! window's own translations: notifications, permissions, Homer's steps.

use std::cell::Cell;
use std::sync::OnceLock;

thread_local! {
    static CHOSEN: Cell<Option<bool>> = const { Cell::new(None) };
}

static SESSION: OnceLock<bool> = OnceLock::new();

/// For a command whose own words are only in English: all of it is, then,
/// not half. Before anything is said.
pub fn keep_to_english() {
    let _ = SESSION.set(false);
}

/// Whether to say things in Greek: `LC_ALL`, `LC_MESSAGES`, `LANG`, and for
/// a service without any of them the computer's own language.
pub fn in_greek() -> bool {
    CHOSEN.get().unwrap_or_else(|| {
        *SESSION.get_or_init(|| {
            // C is no choice of a language: a service may have only that.
            let set = |v: &str| std::env::var(v).ok().filter(|l| !["", "C", "C.UTF-8", "POSIX"].contains(&l.trim()));
            greek(["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set), || {
                std::fs::read_to_string("/etc/locale.conf").ok()
            })
        })
    })
}

fn greek(session: Option<String>, computer: impl Fn() -> Option<String>) -> bool {
    let of_the_computer =
        || computer()?.lines().find_map(|l| l.strip_prefix("LANG=").map(|l| l.trim_matches('"').to_owned()));
    session.or_else(of_the_computer).is_some_and(|l| l.starts_with("el"))
}

/// Runs `f` in Greek or in English, whatever the session's language (the
/// language chosen here holds for this thread only).
pub fn with<T>(greek: bool, f: impl FnOnce() -> T) -> T {
    struct Back(Option<bool>);
    impl Drop for Back {
        fn drop(&mut self) {
            CHOSEN.set(self.0);
        }
    }
    let _back = Back(CHOSEN.replace(Some(greek)));
    f()
}

/// The same for something that takes a while. Every time it goes on, it does
/// so in this language, whichever thread it is on.
pub async fn within<F: Future>(greek: bool, f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    std::future::poll_fn(|cx| with(greek, || f.as_mut().poll(cx))).await
}

/// The words in the session's language.
pub fn either<T>(en: T, el: T) -> T {
    if in_greek() { el } else { en }
}

/// `format!` in the session's language: `say!("Open {app}", "Άνοιγμα: {app}")`.
#[macro_export]
macro_rules! say {
    ($en:literal, $el:literal $(, $arg:expr)* $(,)?) => {
        if $crate::lang::in_greek() { format!($el $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}

/// An Iliada app's name as people see it. Programs give their English name
/// with a notification: it is also the key of the person's rules for it.
pub fn app_name(name: &str) -> &str {
    if in_greek() { greek_name(name).unwrap_or(name) } else { name }
}

/// The Greek name of an app that is called by what it does. A name of its
/// own (Firefox) stays as it is.
pub fn greek_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "Calendar" => "Ημερολόγιο",
        "Contacts" => "Επαφές",
        "Settings" => "Ρυθμίσεις",
        "Homer" => "Όμηρος",
        "Search" => "Αναζήτηση",
        "agora" => "Αγορά",
        "Permission" => "Άδεια",
        "Photos" => "Φωτογραφίες",
        "Media Player" => "Αναπαραγωγή πολυμέσων",
        "Files" => "Αρχεία",
        "Terminal" => "Τερματικό",
        "Text Editor" => "Επεξεργασία κειμένου",
        "Screenshot" => "Στιγμιότυπο οθόνης",
        // From agora.
        "Archive Manager" => "Συμπιεσμένα αρχεία",
        "Calculator" => "Αριθμομηχανή",
        "Chess" => "Σκάκι",
        "Clocks" => "Ρολόγια",
        "Document Viewer" => "Προβολή εγγράφων",
        "Image Viewer" => "Προβολή εικόνων",
        "Mahjongg" => "Ματζόνγκ",
        "Mines" => "Νάρκες",
        "Solitaire" => "Πασιέντζα",
        "Sudoku" => "Σουντόκου",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::task::{Context, Poll};

    use super::*;

    #[test]
    fn the_session_decides_then_the_computer() {
        let conf = |l: &'static str| move || Some(l.to_owned());
        assert!(greek(Some("el_GR.UTF-8".into()), conf("LANG=en_US.UTF-8")));
        assert!(!greek(Some("en_US.UTF-8".into()), conf("LANG=el_GR.UTF-8")));
        // A service that was started without a language.
        assert!(greek(None, conf("LC_TIME=en_US.UTF-8\nLANG=\"el_GR.UTF-8\"\n")));
        assert!(!greek(None, || None));
    }

    #[test]
    fn words_come_in_the_chosen_language() {
        let app = "Firefox";
        assert_eq!(with(false, || say!("Open {app}", "Άνοιγμα: {app}")), "Open Firefox");
        assert_eq!(with(true, || say!("Open {}", "Άνοιγμα: {}", app)), "Άνοιγμα: Firefox");
        assert_eq!(with(true, || app_name("Calendar")), "Ημερολόγιο");
        assert_eq!(with(true, || app_name("Firefox")), "Firefox");
        assert_eq!(with(false, || app_name("Calendar")), "Calendar");
        // Inside another choice, and back again.
        assert!(with(true, || !with(false, in_greek) && in_greek()));
    }

    #[test]
    fn the_language_stays_while_it_waits() {
        let mut waited = false;
        let f = within(true, async {
            let before = in_greek();
            std::future::poll_fn(
                |_| if std::mem::replace(&mut waited, true) { Poll::Ready(()) } else { Poll::Pending },
            )
            .await;
            before && in_greek()
        });
        let mut f = std::pin::pin!(f);
        let mut cx = Context::from_waker(std::task::Waker::noop());
        with(false, || {
            assert!(f.as_mut().poll(&mut cx).is_pending());
            assert!(!in_greek(), "others go on in their own language");
            assert_eq!(f.as_mut().poll(&mut cx), Poll::Ready(true));
        });
    }

    /// Every Rust file under `dir`.
    fn sources(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") {
                found.push(path);
            }
        }
    }

    #[test]
    fn greek_sentences_use_the_greek_names() {
        let mut files = Vec::new();
        for krate in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/..")).unwrap().flatten() {
            let src = krate.path().join("src");
            if src.is_dir() {
                sources(&src, &mut files);
            }
        }
        let mut seen = 0;
        for file in files {
            let code = std::fs::read_to_string(&file).unwrap();
            let code = code.split("#[cfg(test)]").next().unwrap();
            for said in code.lines().flat_map(|l| l.split('"').skip(1).step_by(2)) {
                // A sentence for people. What they may type is in small letters.
                let greek = said.chars().any(|c| ('α'..='ω').contains(&c));
                if !greek || !said.chars().any(char::is_uppercase) {
                    continue;
                }
                seen += 1;
                let named = said
                    .split(|c: char| !c.is_alphanumeric() && c != '-')
                    .find(|w| ["agora", "Homer", "Dock", "Settings", "Privacy"].contains(w));
                assert!(named.is_none(), "{} says {named:?}: {said}", file.display());
            }
        }
        assert!(seen > 200, "only {seen} found");
    }
}
