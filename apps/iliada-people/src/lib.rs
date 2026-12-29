//! What Contacts and Calendar show and change. Both are kept by
//! `iliada-control` (contacts.rs and calendar.rs in crates/iliada-control),
//! which Homer uses too, so all of them always see the same.

pub mod calendar;
pub mod i18n;

use std::path::PathBuf;
use std::time::SystemTime;

use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// ("mobile", "694…"), as the card has them.
    pub details: Vec<(String, String)>,
}

/// Ask `iliada-control contacts` or `calendar`, and read its answer; what it
/// says went wrong is the error.
pub async fn control(what: &str, args: Vec<String>) -> Result<String, String> {
    let out = tokio::process::Command::new("iliada-control").arg(what).args(args).output().await;
    let out = out.map_err(|e| e.to_string())?;
    let said = |b: &[u8]| String::from_utf8_lossy(b).trim().to_owned();
    if out.status.success() { Ok(said(&out.stdout)) } else { Err(said(&out.stderr)) }
}

pub fn people(json: &str) -> Vec<Person> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let one = |v: &Value| Person {
        id: text(&v["id"]),
        name: text(&v["name"]),
        details: v["details"].as_array().into_iter().flatten().map(|d| (text(&d[0]), text(&d[1]))).collect(),
    };
    let all: Value = serde_json::from_str(json).unwrap_or_default();
    all.as_array().into_iter().flatten().map(one).collect()
}

/// The first letter of the first and the last word of a name.
pub fn initials(name: &str) -> String {
    let mut words = name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric()));
    let first = words.next();
    first.into_iter().chain(words.next_back()).flat_map(char::to_uppercase).collect()
}

/// How many were brought in, from what `import` says: "12 events from …" → 12.
pub fn brought(said: &str) -> usize {
    said.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or_default()
}

/// When a contact (or an event of the calendar) was last added, changed or
/// removed, by anyone.
pub fn changed(what: &str) -> Option<SystemTime> {
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    let data = data.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))?;
    data.join("iliada").join(what).metadata().ok()?.modified().ok()
}

/// What Contacts was started for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// Someone Search found, by their id.
    Show(String),
    /// A file to bring in.
    Import(String),
}

pub fn start(asked: &str) -> Option<Start> {
    match asked.strip_prefix("person:") {
        Some(id) => Some(Start::Show(id.to_owned())),
        None => (!asked.is_empty()).then(|| Start::Import(asked.to_owned())),
    }
}

/// A detail's name in the person's language.
pub fn kind(what: &str) -> String {
    match what {
        "mobile" => fl!("mobile"),
        "phone" => fl!("phone"),
        "work phone" => fl!("work-phone"),
        "home phone" => fl!("home-phone"),
        "email" => fl!("email"),
        "birthday" => fl!("birthday"),
        "address" => fl!("address"),
        "company" => fl!("company"),
        "nickname" => fl!("nickname"),
        "note" => fl!("note"),
        other => other.to_owned(),
    }
}

/// What is being written: a new person, or one who is there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Form {
    pub id: Option<String>,
    pub name: String,
    pub fields: Vec<(String, String)>,
}

impl Form {
    /// Everything the card has, and an empty box for what it has not.
    pub fn of(person: Option<&Person>) -> Form {
        let mut form = person.map_or_else(Form::default, |p| Form {
            id: Some(p.id.clone()),
            name: p.name.clone(),
            fields: p.details.clone(),
        });
        for what in ["mobile", "email", "birthday", "address", "company", "note"] {
            let phone = what == "mobile";
            if !form.fields.iter().any(|(w, _)| w == what || (phone && w.ends_with("phone"))) {
                form.fields.push((what.to_owned(), String::new()));
            }
        }
        // Always in the same order, whatever the card's is.
        form.fields.sort_by_key(|(w, _)| place(w));
        form
    }

    /// One more box of this kind, after the others. Returns where.
    pub fn more(&mut self, what: &str) -> usize {
        let at = self.fields.iter().take_while(|(w, _)| place(w) <= place(what)).count();
        self.fields.insert(at, (what.to_owned(), String::new()));
        at
    }

    /// The box this error is about: `iliada-control` quotes what is in it.
    pub fn wrong(&self, error: &str) -> Option<usize> {
        let phone = |w: &str| w == "mobile" || w.ends_with("phone");
        self.fields.iter().position(|(w, v)| {
            let quoted = error.contains(&format!("{:?}", v.trim()));
            match w.as_str() {
                "birthday" => error.contains("write a birthday"),
                "email" => quoted && error.contains("no email address"),
                w => phone(w) && quoted && error.contains("no phone number"),
            }
        })
    }

    /// What `iliada-control contacts` is asked to do.
    pub fn request(&self) -> Vec<String> {
        let mut args: Vec<String> = match &self.id {
            Some(id) => vec!["change".into(), id.clone(), self.name.clone()],
            None => vec!["new".into(), self.name.clone()],
        };
        let filled = self.fields.iter().filter(|(_, v)| !v.trim().is_empty());
        args.extend(filled.map(|(w, v)| format!("{w}={}", v.trim())));
        args
    }
}

fn place(what: &str) -> usize {
    let order = ["mobile", "phone", "home phone", "work phone", "email", "birthday", "address", "company", "nickname"];
    order.iter().position(|w| *w == what).unwrap_or(order.len())
}

/// Whether the list has a place in the window: not when there is nobody at
/// all, but still there when a search finds nobody. The window would move
/// under the search box, and lose the next letter.
pub fn lists(people: Option<usize>, query: &str) -> bool {
    people.is_some_and(|n| n > 0 || !query.is_empty())
}

/// What went wrong, in the person's language.
pub fn trouble(error: &str) -> String {
    for (said, mine) in [
        ("needs a name", fl!("needs-name")),
        ("no phone number", fl!("bad-phone")),
        ("no email address", fl!("bad-email")),
        ("write a birthday", fl!("bad-birthday")),
        ("not there any more", fl!("gone")),
        ("there are no contacts in", fl!("no-contacts-in-file")),
    ] {
        if error.contains(said) {
            return mine;
        }
    }
    fl!("trouble", error = error.trim_start_matches("Error: ").to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ann() -> Person {
        let details = [("email", "ann@example.com"), ("work phone", "210"), ("nickname", "An")];
        Person {
            id: "x".into(),
            name: "Ann".into(),
            details: details.map(|(a, b)| (a.to_owned(), b.to_owned())).to_vec(),
        }
    }

    #[test]
    fn people_are_read() {
        let json = r#"[{"id":"x","name":"Ann","details":[["email","ann@example.com"],["work phone","210"],["nickname","An"]]}]"#;
        assert_eq!(people(json), [ann()]);
        assert!(people("").is_empty());
    }

    #[test]
    fn a_form_has_what_is_there_and_room_for_the_rest() {
        let form = Form::of(Some(&ann()));
        let kinds: Vec<&str> = form.fields.iter().map(|(w, _)| w.as_str()).collect();
        assert_eq!(kinds, ["work phone", "email", "birthday", "address", "company", "nickname", "note"]);
        // Saved without a change, it says the same as the card.
        assert_eq!(form.request(), ["change", "x", "Ann", "work phone=210", "email=ann@example.com", "nickname=An"]);
    }

    #[test]
    fn a_new_person_is_written() {
        let mut form = Form::of(None);
        form.name = "Bob".into();
        form.fields[0].1 = " 694 ".into();
        assert_eq!(form.more("mobile"), 1);
        assert_eq!(form.more("email"), 3);
        form.fields[1].1 = "695".into();
        assert_eq!(form.request(), ["new", "Bob", "mobile=694", "mobile=695"]);
    }

    #[test]
    fn a_wrong_value_is_shown_at_its_box() {
        let mut form = Form::of(Some(&ann()));
        form.more("mobile");
        form.fields[0].1 = "x\"y".into();
        assert_eq!(form.wrong("Error: \"x\\\"y\" is no phone number"), Some(0));
        assert_eq!(form.wrong("Error: \"ann@example.com\" is no email address"), Some(2));
        assert_eq!(form.wrong("Error: write a birthday like 1990-05-03"), Some(3));
        assert_eq!(form.wrong("Error: disk full"), None);
    }

    #[test]
    fn the_list_stays_while_a_search_finds_nobody() {
        assert!(lists(Some(2), "") && lists(Some(0), "z"));
        assert!(!lists(Some(0), "") && !lists(None, ""));
    }

    #[test]
    fn what_went_wrong_is_said_simply() {
        assert_eq!(trouble("Error: \"x\" is no email address"), fl!("bad-email"));
        assert!(trouble("Error: disk full").contains("disk full"));
    }

    #[test]
    fn greek_has_every_english_message() {
        let read = |lang: &str| {
            let path = format!("{}/i18n/{lang}/iliada-people.ftl", env!("CARGO_MANIFEST_DIR"));
            let text = std::fs::read_to_string(path).unwrap();
            assert!(fluent_syntax::parser::parse(text.as_str()).is_ok(), "{lang}");
            let ids = text.lines().filter_map(|l| l.split_once(" = ").map(|(k, _)| k.to_owned()));
            ids.collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(read("en"), read("el"));
    }

    #[test]
    fn how_many_were_brought_in() {
        assert_eq!(brought("12 events from x.ics are in the calendar now."), 12);
        assert_eq!(brought("3 contacts from people.vcf are on this computer now."), 3);
        assert_eq!(brought(""), 0);
    }

    #[test]
    fn a_name_has_initials() {
        for (name, are) in [
            ("Maria Pappas", "MP"),
            ("Νίκος Παππάς", "ΝΠ"),
            ("anna maria (work) lee", "AL"),
            ("Mum", "M"),
            ("  ", ""),
            ("\u{1F600}", ""),
        ] {
            assert_eq!(initials(name), are, "{name}");
        }
    }

    #[test]
    fn contacts_starts_with_a_person_or_a_file() {
        assert_eq!(start("person:a-1"), Some(Start::Show("a-1".into())));
        assert_eq!(start("/home/ann/all.vcf"), Some(Start::Import("/home/ann/all.vcf".into())));
        assert_eq!(start(""), None);
    }
}
