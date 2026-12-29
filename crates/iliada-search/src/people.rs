//! The people in Contacts, as Search finds them: by name, in Greek or Latin
//! letters alike, and by number or email. `iliada-control` keeps the
//! contacts and lists them; choosing one shows them in Contacts.

use std::path::PathBuf;
use std::time::SystemTime;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use crate::{Action, Hit, Kind};

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// ("mobile", "694..."), as `iliada-control contacts json-all` says them.
    #[serde(default)]
    pub details: Vec<(String, String)>,
}

impl Person {
    pub fn key(&self) -> String {
        format!("person:{}", self.id)
    }

    pub fn hit(&self) -> Hit {
        let is = |kinds: &[&str]| self.details.iter().find(|(k, _)| kinds.contains(&k.as_str()));
        let best = is(&["mobile"]).or_else(|| is(&["phone", "home phone", "work phone"])).or_else(|| is(&["email"]));
        let show = vec!["iliada-contacts".into(), self.key()];
        Hit::new(Kind::Person, self.name.clone(), Action::Run(show))
            .subtitle(best.map(|(_, said)| said.clone()).unwrap_or_default())
            .icon_name("org.iliada.Contacts")
            .key(self.key())
    }

    /// How well `query` names this person: each of its words starts one of
    /// the name's. Part of a number or an email will do too.
    pub fn fits(&self, query: &str) -> Option<i64> {
        let query = fold(query.trim());
        if query.chars().count() < 2 {
            return None;
        }
        let name = fold(&self.name);
        let named = |name: &str, query: &str| {
            let parts: Vec<&str> = words(name).collect();
            let mut asked = words(query).peekable();
            asked.peek().is_some() && asked.all(|w| parts.iter().any(|p| p.starts_with(w)))
        };
        if named(&name, &query) {
            return Some(if name.starts_with(&query) { 450 } else { 350 });
        }
        if named(&sounds(&name), &sounds(&query)) {
            return Some(300);
        }
        let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
        let number = query.chars().all(|c| c.is_ascii_digit() || " +-()./".contains(c)).then(|| digits(&query));
        let number = number.filter(|n| n.len() >= 4);
        let known = self.details.iter().any(|(kind, said)| match kind.as_str() {
            "email" => query.chars().count() >= 3 && fold(said).starts_with(&query),
            "mobile" | "phone" | "home phone" | "work phone" => {
                number.as_ref().is_some_and(|n| digits(said).contains(n.as_str()))
            }
            "nickname" | "company" => named(&fold(said), &query),
            _ => false,
        });
        known.then_some(200)
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// When a contact was last added, changed or removed.
pub fn changed() -> Option<SystemTime> {
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    let data = data.or_else(|| Some(crate::home()?.join(".local/share")))?;
    data.join("iliada/contacts").metadata().ok()?.modified().ok()
}

/// Everyone in Contacts.
pub fn load() -> Result<Vec<Person>> {
    let out = std::process::Command::new("iliada-control")
        .args(["contacts", "json-all", ""])
        .stdin(std::process::Stdio::null())
        .output()
        .context("iliada-control did not start")?;
    ensure!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(serde_json::from_slice(&out.stdout)?)
}

/// For comparing names: small letters, no Greek accents ("Τιμολόγιο" is
/// found by "τιμολογιο").
pub fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'ά' => 'α',
            'έ' => 'ε',
            'ή' => 'η',
            'ί' | 'ϊ' | 'ΐ' => 'ι',
            'ό' => 'ο',
            'ύ' | 'ϋ' | 'ΰ' => 'υ',
            'ώ' => 'ω',
            'ς' => 'σ',
            c => c,
        })
        .collect()
}

/// A name as it sounds, in Greek or Latin letters alike: "Γιάννης" is
/// "Giannis", and "Φωτεινή" is "Fotini" or "Photeini". Takes a folded word.
pub fn sounds(word: &str) -> String {
    let mut s = word.to_owned();
    for (from, to) in [
        ("μπ", "b"),
        ("ντ", "d"),
        ("γκ", "g"),
        ("αυ", "av"),
        ("ευ", "ev"),
        ("ου", "u"),
        ("ει", "i"),
        ("οι", "i"),
        ("αι", "e"),
        ("α", "a"),
        ("β", "v"),
        ("γ", "g"),
        ("δ", "d"),
        ("ε", "e"),
        ("ζ", "z"),
        ("η", "i"),
        ("θ", "th"),
        ("ι", "i"),
        ("κ", "k"),
        ("λ", "l"),
        ("μ", "m"),
        ("ν", "n"),
        ("ξ", "x"),
        ("ο", "o"),
        ("π", "p"),
        ("ρ", "r"),
        ("σ", "s"),
        ("τ", "t"),
        ("υ", "i"),
        ("φ", "f"),
        ("χ", "h"),
        ("ψ", "ps"),
        ("ω", "o"),
        // The ways to write the same in Latin letters.
        ("ph", "f"),
        ("ch", "h"),
        ("ks", "x"),
        ("mp", "b"),
        ("nt", "d"),
        ("gk", "g"),
        ("ou", "u"),
        ("ei", "i"),
        ("oi", "i"),
        ("ai", "e"),
        ("y", "i"),
        ("w", "o"),
    ] {
        s = s.replace(from, to);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn maria() -> Person {
        let said = r#"{ "id": "a1", "name": "Μαρία Παπά", "details": [["email", "mp@example.com"],
            ["work phone", "210 555 0100"], ["mobile", "694 555 0123"], ["company", "Blue Door"]] }"#;
        serde_json::from_str(said).unwrap()
    }

    #[test]
    fn people_are_found_by_what_is_known_of_them() {
        for said in ["Μαρία", "μαρια", "παπα", "maria", "maria pa", "papa maria", "6945550", "694 555", "mp@", "blue d"]
        {
            assert!(maria().fits(said).is_some(), "{said}");
        }
        for said in ["", "m", "aria", "maria lee", "210", "05", "example", "door handle", "!!"] {
            assert_eq!(maria().fits(said), None, "{said}");
        }
        assert!(maria().fits("μαρια") > maria().fits("παπα"), "the start of the name first");
    }

    #[test]
    fn a_person_shows_the_mobile_and_opens_in_contacts() {
        let h = maria().hit();
        assert_eq!((h.title.as_str(), h.subtitle.as_str()), ("Μαρία Παπά", "694 555 0123"));
        assert_eq!(h.action, Action::Run(vec!["iliada-contacts".into(), "person:a1".into()]));
        assert_eq!(Person { id: "b".into(), name: "Bob".into(), details: vec![] }.hit().subtitle, "");
    }
}
