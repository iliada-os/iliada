//! `iliada-control contacts <what> …`: the people the person knows, on this
//! computer (nix/intents/contacts.toml). One vCard for each, in
//! `~/.local/share/iliada/contacts`.

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};

use crate::cards::{self, Shelf};
use crate::files::{Files, fold};

/// The most people one answer holds.
const PEOPLE: usize = 30;

/// What `add` takes after the name, and how a vCard calls it.
const DETAILS: [(&str, &str); 7] = [
    ("phone", "TEL;TYPE=CELL"),
    ("email", "EMAIL"),
    ("birthday", "BDAY"),
    ("address", "ADR"),
    ("company", "ORG"),
    ("nickname", "NICKNAME"),
    ("note", "NOTE"),
];

/// The phones as [`person`] names them, for `change`.
const PHONES: [(&str, &str); 4] =
    [("mobile", "TEL;TYPE=CELL"), ("work phone", "TEL;TYPE=WORK"), ("home phone", "TEL;TYPE=HOME"), ("phone", "TEL")];

/// "phone=694…" as a line of a card, or why it is none.
fn line(kinds: &[(&str, &str)], key: &str, value: &str) -> Result<String> {
    let line = kinds.iter().find(|(k, _)| *k == key).with_context(|| format!("no detail {key:?}"))?.1;
    if line.starts_with("TEL") {
        ensure!(digits(value).len() >= 3, "{value:?} is no phone number");
    }
    match key {
        "email" => ensure!(value.contains('@') && !value.contains(' '), "{value:?} is no email address"),
        "birthday" => {
            let day = value.strip_prefix("--").map_or(value.to_owned(), |rest| format!("2000-{rest}"));
            day.parse::<chrono::NaiveDate>().ok().context("write a birthday like 1990-05-03")?;
        }
        _ => {}
    }
    // An address is a street, a town…: here all of it is the street.
    let value = if key == "address" { format!(";;{};;;;", cards::escaped(value)) } else { cards::escaped(value) };
    Ok(format!("{line}:{value}"))
}

/// The lines of a card that say this name.
fn name_lines(name: &str) -> String {
    let written = cards::escaped(name);
    let (given, family) = written.rsplit_once(' ').unwrap_or((&written, ""));
    format!("FN:{written}\nN:{family};{given};;;\n")
}

#[derive(Debug)]
pub struct Contacts {
    shelf: Shelf,
    files: Files,
    trash: std::path::PathBuf,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Person {
    name: String,
    /// ("mobile", "694…"), in the order of the card.
    details: Vec<(&'static str, String)>,
    /// Only the digits.
    numbers: Vec<String>,
}

fn digits(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

fn person(lines: &[cards::Line]) -> Person {
    let mut p = Person::default();
    let of = |name: &str| lines.iter().find(|l| l.name == name);
    p.name = of("FN").map(|l| cards::plain(&l.value)).unwrap_or_default();
    if p.name.is_empty()
        && let Some(n) = of("N")
    {
        let parts = cards::parts(&n.value);
        let given = [1, 2, 0].iter().filter_map(|i| parts.get(*i)).filter(|s| !s.is_empty());
        p.name = given.cloned().collect::<Vec<_>>().join(" ");
    }
    for l in lines {
        let said = cards::parts(&l.value).into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        if said.is_empty() {
            continue;
        }
        let what = match l.name.as_str() {
            "TEL" => {
                p.numbers.push(digits(&said));
                let types = l.types();
                let is = |t: &str| types.iter().any(|x| x == t);
                match () {
                    () if is("cell") => "mobile",
                    () if is("work") => "work phone",
                    () if is("home") => "home phone",
                    () => "phone",
                }
            }
            "EMAIL" => "email",
            "BDAY" => "birthday",
            "ADR" => "address",
            "ORG" => "company",
            "NICKNAME" => "nickname",
            "NOTE" => "note",
            _ => continue,
        };
        let said = match (l.name.as_str(), said.parse::<u32>()) {
            ("BDAY", Ok(_)) if said.len() == 8 => format!("{}-{}-{}", &said[..4], &said[4..6], &said[6..]),
            _ => said,
        };
        // "tel:+30…" in newer cards.
        p.details.push((what, said.strip_prefix("tel:").unwrap_or(&said).replace('\n', " ")));
    }
    if p.name.is_empty() {
        // A company, or an address that was only written to.
        p.name = of("ORG").or_else(|| of("EMAIL")).map(|l| cards::parts(&l.value).join(" ")).unwrap_or_default();
    }
    p.name = p.name.split_whitespace().collect::<Vec<_>>().join(" ");
    p
}

/// A name as it sounds, in Greek or Latin letters alike: "Γιάννης" is
/// "Giannis", and "Φωτεινή" is "Fotini" or "Photeini". Takes a folded word.
fn sounds(word: &str) -> String {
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

impl Person {
    fn fits(&self, words: &[String]) -> bool {
        let details: Vec<&str> = self.details.iter().map(|(_, d)| d.as_str()).collect();
        let all = fold(&format!("{} {}", self.name, details.join(" ")));
        words.iter().all(|w| {
            let number = digits(w);
            all.contains(w.as_str()) || (number.len() >= 3 && self.numbers.iter().any(|n| n.contains(&number)))
        })
    }

    fn said(&self) -> String {
        let details: Vec<String> = self.details.iter().map(|(what, d)| format!("{what} {d}")).collect();
        if details.is_empty() { self.name.clone() } else { format!("{}: {}", self.name, details.join("; ")) }
    }
}

type Card = (std::path::PathBuf, Person, String);

/// Those with all these words in them; if none, those whose name sounds
/// like that. Everyone, when no word is given.
fn fitting(mut all: Vec<Card>, words: &str) -> Vec<Card> {
    let words: Vec<String> = words.split_whitespace().map(fold).collect();
    if all.iter().any(|(_, p, _)| p.fits(&words)) {
        all.retain(|(_, p, _)| p.fits(&words));
        return all;
    }
    let heard: Vec<String> = words.iter().map(|w| sounds(w)).collect();
    all.retain(|(_, p, _)| {
        let name = sounds(&fold(&p.name));
        heard.iter().all(|w| name.contains(w.as_str()))
    });
    all
}

impl Contacts {
    pub fn new(home: &Path, data: &Path, trash: &Path) -> Result<Self> {
        let shelf = Shelf { dir: data.join("iliada/contacts"), ending: "vcf" };
        Ok(Self { shelf, files: Files::new(home, trash)?, trash: trash.to_path_buf() })
    }

    pub fn run(&self, args: &[String]) -> Result<String> {
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["find", words] => self.find(words),
            // For programs (iliada-assistant's lookups.rs).
            ["json", name] => Ok(self.named(name).to_string()),
            // For the Contacts window: everyone, and the one it shows.
            ["json-all", words] => Ok(self.everyone(words).to_string()),
            ["new", name, details @ ..] => self.new_card(name, details),
            ["change", id, name, details @ ..] => self.change(id, name, details),
            ["remove-id", id] => {
                let (path, p, _) = self.one(id)?;
                self.shelf.trash(&path, &p.name, &self.trash)?;
                Ok(format!("{} is in the Trash.", p.name))
            }
            ["add", name, details @ ..] => self.add(name, details),
            ["import", file] => self.import(file),
            ["remove", name] => self.remove(name),
            _ => bail!(
                "usage: iliada-control contacts find <words> | add <name> [phone=…] [email=…] [birthday=…] \
                 [address=…] [company=…] [nickname=…] [note=…] | import <file.vcf> | remove <name>"
            ),
        }
    }

    fn all(&self) -> Vec<Card> {
        let mut all: Vec<_> = self
            .shelf
            .all()
            .into_iter()
            .filter_map(|(path, text)| {
                let (lines, whole) = cards::blocks(&text, "VCARD").into_iter().next()?;
                Some((path, person(&lines), whole))
            })
            .collect();
        all.sort_by_key(|(_, p, _)| fold(&p.name));
        all
    }

    fn everyone(&self, words: &str) -> serde_json::Value {
        let all = fitting(self.all(), words);
        let one =
            |(path, p, _): &Card| serde_json::json!({ "id": Shelf::id(path), "name": p.name, "details": p.details });
        all.iter().map(one).collect::<Vec<_>>().into()
    }

    fn one(&self, id: &str) -> Result<Card> {
        self.all().into_iter().find(|(path, _, _)| Shelf::id(path) == id).context("this contact is not there any more")
    }

    /// Someone new, also when another is called the same.
    fn new_card(&self, name: &str, details: &[&str]) -> Result<String> {
        let id = cards::new_id()?;
        let path = self.shelf.path(&id);
        let blank = format!("BEGIN:VCARD\nVERSION:3.0\nUID:{id}\n");
        self.write(&path, &Person::default(), &blank, name, details)
    }

    /// This name and these details, and no others. What stays the same is
    /// left as it was written, and so is what this does not know (a picture).
    fn change(&self, id: &str, name: &str, details: &[&str]) -> Result<String> {
        let (path, old, card) = self.one(id)?;
        self.write(&path, &old, &card, name, details)
    }

    fn write(&self, path: &Path, old: &Person, card: &str, name: &str, details: &[&str]) -> Result<String> {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        ensure!(!name.is_empty(), "a contact needs a name");
        let mut wanted = Vec::new();
        for d in details {
            let (key, value) = d.split_once('=').with_context(|| format!("{d:?}: write it as name=value"))?;
            if !value.trim().is_empty() {
                wanted.push((key, value.trim()));
            }
        }
        let mut out = String::new();
        for raw in card.lines().filter(|l| !l.eq_ignore_ascii_case("END:VCARD")) {
            let Some(line) = cards::parse(raw) else { continue };
            let keep = if matches!(line.name.as_str(), "FN" | "N") {
                name == old.name
            } else if let Some((what, said)) = person(&[line]).details.first() {
                let there = wanted.iter().position(|(k, v)| k == what && v == said);
                there.map(|i| wanted.remove(i)).is_some()
            } else {
                true
            };
            if keep {
                out.push_str(raw);
                out.push('\n');
            }
        }
        if name != old.name {
            out.push_str(&name_lines(&name));
        }
        let kinds: Vec<_> = PHONES.iter().chain(DETAILS.iter().filter(|(k, _)| *k != "phone")).copied().collect();
        for (key, value) in wanted {
            out.push_str(&line(&kinds, key, value)?);
            out.push('\n');
        }
        self.shelf.put(path, &format!("{out}END:VCARD\n"))?;
        Ok(format!("Saved {name}."))
    }

    /// Those with this in their name, also as Greek says whose something is
    /// ("της Μαρίας", "του Νίκου").
    fn named(&self, name: &str) -> serde_json::Value {
        let words: Vec<String> = name.split_whitespace().map(fold).collect();
        let stem = |w: &String| {
            let short = w.strip_suffix("ου").or_else(|| w.strip_suffix('σ')).filter(|s| s.chars().count() > 2);
            short.unwrap_or(w).to_owned()
        };
        let all = self.all();
        let of = |words: &[String], as_heard: bool| -> Vec<serde_json::Value> {
            let fits = |p: &Person| {
                let name = if as_heard { sounds(&fold(&p.name)) } else { fold(&p.name) };
                !words.is_empty() && words.iter().all(|w| name.split_whitespace().any(|n| n.starts_with(w.as_str())))
            };
            let found = all.iter().filter(|(_, p, _)| fits(p)).take(PEOPLE);
            found.map(|(_, p, _)| serde_json::json!({ "name": p.name, "details": p.details })).collect()
        };
        // As written first, then as Greek bends it, then in the other letters.
        let stems: Vec<String> = words.iter().map(stem).collect();
        let heard = |w: &[String]| w.iter().map(|w| sounds(w)).collect::<Vec<_>>();
        [(words.clone(), false), (stems.clone(), false), (heard(&words), true), (heard(&stems), true)]
            .iter()
            .map(|(w, as_heard)| of(w, *as_heard))
            .find(|found| !found.is_empty())
            .unwrap_or_default()
            .into()
    }

    fn find(&self, words: &str) -> Result<String> {
        let words: Vec<String> = words.split_whitespace().map(fold).collect();
        ensure!(words.iter().any(|w| w.chars().count() > 1), "say a name, a number or an email");
        let all = self.all();
        if all.is_empty() {
            return Ok("There are no contacts on this computer yet. They can be added one by one, or from a .vcf \
                       file that a phone or an email account exports."
                .into());
        }
        let there = all.len();
        let found: Vec<String> = fitting(all, &words.join(" ")).iter().map(|(_, p, _)| p.said()).collect();
        let mut out = found.iter().take(PEOPLE).cloned().collect::<Vec<_>>();
        if found.len() > PEOPLE {
            out.push(format!("({} in all: add a word)", found.len()));
        }
        Ok(if out.is_empty() { format!("None of the {there} contacts fits.") } else { out.join("\n") })
    }

    /// A new person, or more about one who is there.
    fn add(&self, name: &str, details: &[&str]) -> Result<String> {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        ensure!(!name.is_empty(), "a contact needs a name");
        let mut new = Vec::new();
        for d in details {
            let (key, value) = d.split_once('=').with_context(|| format!("{d:?}: write it as name=value"))?;
            if !value.trim().is_empty() {
                new.push((key, line(&DETAILS, key, value.trim())?));
            }
        }
        let same: Vec<_> = self.all().into_iter().filter(|(_, p, _)| fold(&p.name) == fold(&name)).collect();
        match same.as_slice() {
            [] => {
                let id = cards::new_id()?;
                let lines: String = new.iter().map(|(_, l)| format!("{l}\n")).collect();
                let name_lines = name_lines(&name);
                let card = format!("BEGIN:VCARD\nVERSION:3.0\nUID:{id}\n{name_lines}{lines}END:VCARD\n");
                self.shelf.put(&self.shelf.path(&id), &card)?;
                Ok(format!("Added {name}."))
            }
            [(path, old, card)] => {
                ensure!(!new.is_empty(), "{} is there already", old.name);
                let had = |key: &str, line: &str| {
                    let (lines, _) = &cards::blocks(&format!("BEGIN:VCARD\n{line}\nEND:VCARD\n"), "VCARD")[0];
                    let fresh = person(lines);
                    let number = fresh.numbers.first();
                    number.is_some_and(|n| old.numbers.contains(n))
                        || (key != "phone" && fresh.details.iter().all(|d| old.details.contains(d)))
                };
                let more: Vec<_> = new.iter().filter(|(k, l)| !had(k, l)).collect();
                for (key, _) in &more {
                    let one = matches!(*key, "birthday" | "company");
                    let there = old.details.iter().find(|(what, _)| one && what == key).map(|(_, d)| d.as_str());
                    ensure!(there.is_none(), "{} has a {key} already: {}", old.name, there.unwrap_or_default());
                }
                if more.is_empty() {
                    return Ok(format!("{} has that already.", old.name));
                }
                let lines: String = more.iter().map(|(_, l)| format!("{l}\n")).collect();
                let end = card.trim_end().rfind('\n').context("this contact's file is damaged")? + 1;
                self.shelf.put(path, &format!("{}{lines}{}", &card[..end], &card[end..]))?;
                Ok(format!("Added to {}.", old.name))
            }
            many => bail!("{} contacts are called {name}: add it to one of them by hand", many.len()),
        }
    }

    fn import(&self, file: &str) -> Result<String> {
        let text = self.files.text(file)?;
        let cards = cards::blocks(&text, "VCARD");
        ensure!(!cards.is_empty(), "there are no contacts in {file}: it takes a .vcf file");
        let mut n = 0;
        for (lines, whole) in &cards {
            if person(lines).name.is_empty() {
                continue;
            }
            // Without an id of its own, the same card is the same person.
            let uid = lines.iter().find(|l| l.name == "UID").map_or(whole.as_str(), |l| l.value.trim());
            self.shelf.put_many(&self.shelf.path(uid), whole)?;
            n += 1;
        }
        Ok(format!("{n} contacts from {file} are on this computer now."))
    }

    fn remove(&self, name: &str) -> Result<String> {
        let all = self.all();
        let same: Vec<_> = all.iter().filter(|(_, p, _)| fold(&p.name) == fold(name.trim())).collect();
        match same.as_slice() {
            [] => bail!("no contact is called {name}: find the whole name first"),
            [(path, p, _)] => {
                self.shelf.trash(path, &p.name, &self.trash)?;
                Ok(format!("{} is in the Trash.", p.name))
            }
            many => bail!("{} contacts are called {name}: which one is not clear", many.len()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(tempfile::TempDir, Contacts);

    fn home() -> Home {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join(".local/share");
        let c = Contacts::new(t.path(), &data, &data.join("Trash")).unwrap();
        Home(t, c)
    }

    impl Home {
        fn go(&self, args: &[&str]) -> Result<String> {
            self.1.run(&args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>())
        }
    }

    #[test]
    fn a_person_is_added_found_and_removed() {
        let h = home();
        assert!(h.go(&["find", "maria"]).unwrap().contains("no contacts on this computer yet"));
        h.go(&["add", "Μαρία Παππά", "phone=+30 694 123 4567", "email=maria@example.com"]).unwrap();
        h.go(&["add", "Nikos", "address=Main St 5, Athens"]).unwrap();
        let maria = "Μαρία Παππά: mobile +30 694 123 4567; email maria@example.com";
        for words in ["μαρια", "παππα μαρ", "6941234", "maria@example"] {
            assert_eq!(h.go(&["find", words]).unwrap(), maria, "{words}");
        }
        assert_eq!(h.go(&["find", "athens"]).unwrap(), "Nikos: address Main St 5, Athens");
        assert_eq!(h.go(&["find", "eleni"]).unwrap(), "None of the 2 contacts fits.");
        assert!(h.go(&["find", "a"]).is_err(), "not everyone at once");
        assert!(h.go(&["remove", "Μαρία"]).is_err(), "only by the whole name");
        h.go(&["remove", "μαρια παππα"]).unwrap();
        assert_eq!(h.go(&["find", "μαρια"]).unwrap(), "None of the 1 contacts fits.");
        // From the Trash it can come back.
        let trashed = h.0.path().join(".local/share/Trash/files/Μαρία Παππά.vcf");
        std::fs::rename(&trashed, h.1.shelf.dir.join("Μαρία Παππά.vcf")).unwrap();
        assert_eq!(h.go(&["find", "μαρια"]).unwrap(), maria);
        h.go(&["add", "../x/.y"]).unwrap();
        h.go(&["remove", "../x/.y"]).unwrap();
        assert!(h.0.path().join(".local/share/Trash/files/x.y.vcf").exists(), "a name is no path");
    }

    #[test]
    fn a_name_is_found_in_greek_or_latin_letters() {
        for (greek, latin) in [
            ("Μαρία", "Maria"),
            ("Γιώργος", "Giorgos"),
            ("Σταύρος", "Stavros"),
            ("Μπάμπης", "Mpampis"),
            ("Μπάμπης", "Babis"),
            ("Χρήστος", "Christos"),
            ("Φωτεινή", "Photini"),
            ("Αλέξανδρος", "Aleksandros"),
            ("Κυριακή", "Kyriaki"),
        ] {
            assert_eq!(sounds(&fold(greek)), sounds(&fold(latin)), "{greek} {latin}");
        }
        let Home(_t, c) = home();
        c.add("Maria Pappas", &["phone=6912345678"]).unwrap();
        c.add("Νίκος Παππάς", &["phone=6987654321"]).unwrap();
        let who =
            |name: &str| c.named(name).as_array().unwrap().iter().map(|p| p["name"].to_string()).collect::<String>();
        assert_eq!(who("Μαρίας"), "\"Maria Pappas\"");
        assert_eq!(who("Nikos"), "\"Νίκος Παππάς\"");
        assert_eq!(who("Nik"), "\"Νίκος Παππάς\"");
        // What is written that way comes first.
        assert_eq!(who("Pappas"), "\"Maria Pappas\"");
        assert_eq!(who("Ελένη"), "");
        assert!(c.find("Μαρία").unwrap().contains("6912345678"));
        assert!(c.find("Ελένη").unwrap().starts_with("None"));
    }

    #[test]
    fn a_name_is_found_as_greek_bends_it() {
        let h = home();
        for name in ["Μαρία Παππά", "Νίκος Μαρής", "Ann Lee"] {
            h.go(&["add", name, "phone=694"]).unwrap();
        }
        let names = |asked: &str| -> Vec<String> {
            let found: serde_json::Value = serde_json::from_str(&h.go(&["json", asked]).unwrap()).unwrap();
            found.as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap().to_owned()).collect()
        };
        assert_eq!(names("Μαρίας"), ["Μαρία Παππά"]);
        assert_eq!(names("νίκου μαρή"), ["Νίκος Μαρής"]);
        assert_eq!(names("μαρ").len(), 2);
        assert_eq!(names("ann"), ["Ann Lee"]);
        assert!(names("lean").is_empty() && names("").is_empty() && names("694").is_empty());
    }

    #[test]
    fn more_about_someone_goes_to_the_same_contact() {
        let h = home();
        h.go(&["add", "Maria", "phone=694 1"]).unwrap();
        h.go(&["add", "maria", "phone=210 5", "birthday=1990-05-03"]).unwrap();
        assert_eq!(h.go(&["add", "Maria", "phone=6941"]).unwrap(), "Maria has that already.");
        assert_eq!(h.go(&["find", "maria"]).unwrap(), "Maria: mobile 694 1; mobile 210 5; birthday 1990-05-03");
        assert!(h.go(&["add", "Maria"]).is_err());
        assert!(h.go(&["add", "Maria", "birthday=1991-05-03"]).is_err(), "nothing is written over");
        for bad in ["birthday=May", "email=x", "phone=no", "shoe=42", "x"] {
            assert!(h.go(&["add", "New", bad]).is_err(), "{bad}");
        }
        assert_eq!(h.1.all().len(), 1);
    }

    #[test]
    fn a_change_keeps_what_the_window_does_not_show() {
        let h = home();
        let card = "BEGIN:VCARD\nVERSION:3.0\nUID:x\nFN:Ann Lee\nN:Lee;Ann;;;\nTEL;TYPE=WORK,VOICE:210 5\n\
                    TEL;TYPE=CELL:694 1\nADR;TYPE=HOME:;;Main St 5;Athens;;;\nPHOTO;ENCODING=b:AAAA\nEND:VCARD\n";
        std::fs::write(h.0.path().join("a.vcf"), card.repeat(2).replacen("UID:x", "UID:y", 1)).unwrap();
        h.go(&["import", "a.vcf"]).unwrap();
        let all: serde_json::Value = serde_json::from_str(&h.go(&["json-all", ""]).unwrap()).unwrap();
        let ids: Vec<&str> = all.as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap()).collect();
        assert_eq!(ids.len(), 2, "two with the same name");
        let found = |words: &str| h.go(&["json-all", words]).unwrap().matches("\"id\"").count();
        assert_eq!((found("a"), found("αν"), found("210"), found("bob")), (2, 2, 2, 0));
        let same = ["work phone=210 5", "address=Main St 5, Athens"];
        let change = |name: &str, more: &[&str]| h.go(&[&["change", ids[0], name], &same[..], more].concat());
        change("Ann Lee", &["mobile=694 2", "home phone=211", "email="]).unwrap();
        let (_, p, text) = h.1.one(ids[0]).unwrap();
        let details: Vec<String> = p.details.iter().map(|(k, v)| format!("{k}={v}")).collect();
        assert_eq!(details, [same[0], same[1], "mobile=694 2", "home phone=211"]);
        for as_it_was in ["TYPE=WORK,VOICE:210 5", "TYPE=HOME:;;Main St 5;Athens", "PHOTO;ENCODING=b:AAAA", "N:Lee;Ann"]
        {
            assert!(text.contains(as_it_was), "{as_it_was} in {text}");
        }
        change("Ann Marie Poe", &[]).unwrap();
        let (_, p, text) = h.1.one(ids[0]).unwrap();
        assert_eq!((p.name.as_str(), p.details.len()), ("Ann Marie Poe", 2));
        assert!(text.contains("N:Poe;Ann Marie;;;") && !text.contains("Lee"));
        // Nothing is saved when one of them is wrong, and the other is as it was.
        assert!(change("Ann", &["email=x"]).is_err() && change(" ", &[]).is_err());
        assert_eq!(h.1.one(ids[0]).unwrap().1.name, "Ann Marie Poe");
        assert!(h.go(&["change", "../a", "Ann"]).is_err());
        assert_eq!(h.1.one(ids[1]).unwrap().1.name, "Ann Lee");
        h.go(&["new", "Ann Lee", "work phone=211", "mobile=695"]).unwrap();
        assert_eq!(h.go(&["find", "695"]).unwrap(), "Ann Lee: work phone 211; mobile 695", "someone else");
        assert!(h.go(&["new", " "]).is_err() && h.go(&["new", "Bob", "phone=x"]).is_err());
        h.go(&["remove-id", ids[1]]).unwrap();
        assert!(h.go(&["remove-id", ids[1]]).is_err());
        assert_eq!(h.1.all().len(), 2);
    }

    #[test]
    fn a_phones_export_comes_in_once() {
        let h = home();
        let file = "BEGIN:VCARD\r\nVERSION:2.1\r\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=CE=A0=CE=B1;=CE=95=CE=BB;;;\r\n\
                    TEL;CELL:694\r\nEND:VCARD\r\nBEGIN:VCARD\r\nVERSION:3.0\r\nUID:x\r\nFN:Dr. Who\r\n\
                    TEL;TYPE=WORK:210\r\nPHOTO;ENCODING=b:AAAA\r\n BBBB\r\nEND:VCARD\r\nBEGIN:VCARD\r\nEND:VCARD\r\n";
        std::fs::write(h.0.path().join("all.vcf"), file).unwrap();
        for _ in 0..2 {
            assert!(h.go(&["import", "~/all.vcf"]).unwrap().starts_with("2 contacts"));
            assert_eq!(h.go(&["find", "ελ"]).unwrap(), "Ελ Πα: mobile 694");
            assert_eq!(h.go(&["find", "who"]).unwrap(), "Dr. Who: work phone 210");
            assert_eq!(h.1.all().len(), 2);
        }
        assert!(h.1.all().iter().any(|(_, _, card)| card.contains("AAAABBBB")), "the picture stays");
        std::fs::write(h.0.path().join("no.txt"), "hello").unwrap();
        assert!(h.go(&["import", "no.txt"]).is_err());
        assert!(h.go(&["import", "/etc/hosts"]).is_err());
    }

    #[test]
    fn only_the_person_can_read_them() {
        use std::os::unix::fs::PermissionsExt;
        let h = home();
        h.go(&["add", "Maria", "note=x\nEND:VCARD\nBEGIN:VCARD"]).unwrap();
        let (path, p, _) = &h.1.all()[0];
        assert_eq!(p.name, "Maria");
        assert_eq!(p.details, [("note", "x END:VCARD BEGIN:VCARD".to_owned())], "a note stays a note");
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(path.parent().unwrap().metadata().unwrap().permissions().mode() & 0o777, 0o700);
    }
}
