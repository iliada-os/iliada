//! Plain questions this computer can answer by itself, at once: what time it
//! is, what is on in the calendar, someone's phone number. Like the rest of
//! `quick.rs` they work without a model and nothing leaves the computer.

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::quick::{Quick, after, before, first, is};

const CLOCK: &str = "look_at_clock";
const CALENDAR: &str = "look_at_calendar";
const CONTACT: &str = "look_up_contact";

pub fn is_one(tool: &str) -> bool {
    [CLOCK, CALENDAR, CONTACT].contains(&tool)
}

pub fn describe(tool: &str) -> Option<&'static str> {
    match tool {
        CLOCK => Some("Look at the clock"),
        CALENDAR => Some("Look in the calendar"),
        CONTACT => Some("Look in the contacts"),
        _ => None,
    }
}

const TIME: [&str; 16] = [
    "what time is it",
    "what's the time",
    "what is the time",
    "the time",
    "what day is it",
    "what day is it today",
    "what day is today",
    "what's the date",
    "what is the date",
    "what's the date today",
    "what's today's date",
    "what is today's date",
    "τι ώρα είναι",
    "τι μέρα είναι",
    "τι μέρα είναι σήμερα",
    "τι ημερομηνία έχουμε",
];

/// How each day is said, and how the calendar calls it.
const DAYS: [(&str, &str); 18] = [
    ("today", "today"),
    ("tomorrow", "tomorrow"),
    ("monday", "monday"),
    ("tuesday", "tuesday"),
    ("wednesday", "wednesday"),
    ("thursday", "thursday"),
    ("friday", "friday"),
    ("saturday", "saturday"),
    ("sunday", "sunday"),
    ("σήμερα", "today"),
    ("αύριο", "tomorrow"),
    ("δευτέρα", "monday"),
    ("τρίτη", "tuesday"),
    ("τετάρτη", "wednesday"),
    ("πέμπτη", "thursday"),
    ("παρασκευή", "friday"),
    ("σάββατο", "saturday"),
    ("κυριακή", "sunday"),
];

/// With a day after them.
const ON: [&str; 10] = [
    "what's on",
    "what is on",
    "what do i have",
    "do i have anything",
    "is anything on",
    "anything on",
    "am i free",
    "τι έχω να κάνω",
    "τι έχω",
    "έχω κάτι",
];

/// These name the calendar: without a day, today is meant.
const MY_CALENDAR: [&str; 9] = [
    "what's in my calendar",
    "what is in my calendar",
    "what's on my calendar",
    "what is on my calendar",
    "show my calendar",
    "my calendar",
    "τι έχω στο ημερολόγιο",
    "δείξε μου το ημερολόγιό μου",
    "το ημερολόγιό μου",
];

fn day(text: &str) -> Option<&'static str> {
    let text = first(text, &["on", "for", "την", "τη", "το", "για"]).unwrap_or(text);
    DAYS.iter().find(|(said, _)| is(text, &[said])).map(|(_, day)| *day)
}

fn calendar(text: &str) -> Option<&'static str> {
    if let Some(rest) = first(text, &MY_CALENDAR) {
        return if rest.is_empty() { Some("today") } else { day(rest) };
    }
    day(first(text, &ON)?)
}

/// What is asked about someone, and the words of a card's details for it.
const ASKED: [(&str, &str); 10] = [
    ("phone number", "phone"),
    ("mobile number", "phone"),
    ("number", "phone"),
    ("phone", "phone"),
    ("mobile", "phone"),
    ("email address", "email"),
    ("email", "email"),
    ("home address", "address"),
    ("address", "address"),
    ("birthday", "birthday"),
];

const ASKED_IN_GREEK: [(&str, &str); 6] = [
    ("τηλέφωνο", "phone"),
    ("κινητό", "phone"),
    ("νούμερο", "phone"),
    ("email", "email"),
    ("διεύθυνση", "address"),
    ("γενέθλια", "birthday"),
];

/// "what is Maria's number", "το τηλέφωνο της Μαρίας": who, and what.
fn contact(text: &str) -> Option<(String, &'static str)> {
    let t = first(text, &["what is", "what's", "when is", "when's", "tell me", "give me", "show me"]).unwrap_or(text);
    let english = || {
        let (rest, what) = ASKED.iter().find_map(|(said, what)| Some((before(t, said)?, *what)))?;
        let who = ["'s", "’s", "s'", "s’"].iter().find_map(|e| {
            let who = rest.strip_suffix(e)?;
            Some(if e.starts_with('s') { format!("{who}s") } else { who.to_owned() })
        })?;
        Some((who, what))
    };
    let greek = || {
        let t = first(t, &["ποιο είναι", "ποια είναι", "πότε είναι", "πότε έχει", "πες μου", "δώσε μου"]).unwrap_or(t);
        let t = first(t, &["το", "τη", "την", "τα"]).unwrap_or(t);
        let (rest, what) = ASKED_IN_GREEK.iter().find_map(|(said, what)| Some((after(t, said)?, *what)))?;
        Some((first(rest, &["του", "της"])?.to_owned(), what))
    };
    let (who, what) = english().or_else(greek)?;
    let words = who.split_whitespace().count();
    let name = |w: &str| w.chars().all(|c| c.is_alphabetic() || matches!(c, '-' | '.' | '\''));
    let other = is(&who, &["today", "it", "who", "what", "this", "that", "company", "someone"]);
    ((1..=3).contains(&words) && who.split_whitespace().all(name) && !other).then_some((who, what))
}

/// `text`: without politeness and question mark.
pub fn parse(text: &str) -> Option<Quick> {
    let quick = |tool, input| Some(Quick { tool, input });
    if is(text, &TIME) {
        return quick(CLOCK, json!({}));
    }
    if let Some(day) = calendar(text) {
        return quick(CALENDAR, json!({ "day": day }));
    }
    let (who, what) = contact(text)?;
    quick(CONTACT, json!({ "who": who, "what": what }))
}

/// Looks. JSON, like the tools.
pub async fn run(tool: &str, input: &Value) -> Result<String> {
    let of = |key: &str| input[key].as_str().unwrap_or_default().to_owned();
    match tool {
        CLOCK => Ok(json!(iliada_bundle::day_and_time()).to_string()),
        CALENDAR => ask("org.iliada.Calendar", ["calendar", "json", &of("day")]).await,
        CONTACT => {
            let (who, what) = (of("who"), of("what"));
            let found: Value = serde_json::from_str(&ask("org.iliada.Contacts", ["contacts", "json", &who]).await?)?;
            let known = known(&found, &what);
            // Nothing about this one: the model may know where else to look.
            ensure!(!known.is_empty(), "the contacts on this computer have no {what} for {who}");
            Ok(Value::from(known).to_string())
        }
        _ => bail!("{tool} looks at nothing"),
    }
}

async fn ask(app: &str, args: [&str; 3]) -> Result<String> {
    crate::intents::may_use(app, if args[0] == "contacts" { "Contacts" } else { "Calendar" })?;
    let out = tokio::process::Command::new("iliada-control").args(args).stdin(std::process::Stdio::null()).output();
    let out = tokio::time::timeout(std::time::Duration::from_secs(10), out).await.context("it took too long")??;
    ensure!(out.status.success(), "{}", crate::intents::said(&String::from_utf8_lossy(&out.stderr)));
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Of the people found, what was asked: `[name, kind, value]` each.
fn known(found: &Value, what: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for p in found.as_array().into_iter().flatten() {
        for d in p["details"].as_array().into_iter().flatten() {
            let kind = d[0].as_str().unwrap_or_default();
            if kind == what || (what == "phone" && (kind.ends_with("phone") || kind == "mobile")) {
                out.push(json!([p["name"], kind, d[1]]));
            }
        }
    }
    out
}

const WEEKDAYS: [(&str, &str); 7] = [
    ("Monday", "Δευτέρα"),
    ("Tuesday", "Τρίτη"),
    ("Wednesday", "Τετάρτη"),
    ("Thursday", "Πέμπτη"),
    ("Friday", "Παρασκευή"),
    ("Saturday", "Σάββατο"),
    ("Sunday", "Κυριακή"),
];

const MONTHS: [(&str, &str); 12] = [
    ("January", "Ιανουαρίου"),
    ("February", "Φεβρουαρίου"),
    ("March", "Μαρτίου"),
    ("April", "Απριλίου"),
    ("May", "Μαΐου"),
    ("June", "Ιουνίου"),
    ("July", "Ιουλίου"),
    ("August", "Αυγούστου"),
    ("September", "Σεπτεμβρίου"),
    ("October", "Οκτωβρίου"),
    ("November", "Νοεμβρίου"),
    ("December", "Δεκεμβρίου"),
];

/// "Monday 2026-12-28 14:05" as a sentence.
fn clock(el: bool, now: &str) -> Option<String> {
    let mut words = now.split(' ');
    let (weekday, date, time) = (words.next()?, words.next()?, words.next()?);
    let mut date = date.split('-').skip(1).map(|n| n.parse::<usize>().ok());
    let month = MONTHS.get(date.next()??.checked_sub(1)?)?;
    let day = date.next()??;
    let greek = WEEKDAYS.iter().find(|(en, _)| *en == weekday)?.1;
    Some(if el {
        format!("Είναι {time}, {greek} {day} {}.", month.1)
    } else {
        format!("It is {time} on {weekday} {day} {}.", month.0)
    })
}

fn day_said(el: bool, day: &str) -> String {
    match (day, el) {
        ("today", false) => "Today".into(),
        ("today", true) => "Σήμερα".into(),
        ("tomorrow", false) => "Tomorrow".into(),
        ("tomorrow", true) => "Αύριο".into(),
        _ => {
            let named = WEEKDAYS.iter().find(|(en, _)| en.eq_ignore_ascii_case(day)).copied().unwrap_or_default();
            if el { named.1.to_owned() } else { format!("On {}", named.0) }
        }
    }
}

fn agenda(el: bool, day: &str, events: &[Value]) -> String {
    let day = day_said(el, day);
    if events.is_empty() {
        return if el {
            format!("{day}: τίποτα στο ημερολόγιο αυτού του υπολογιστή.")
        } else {
            format!("{day} there is nothing in the calendar on this computer.")
        };
    }
    let one = |e: &Value| {
        let text = |k: &str| e[k].as_str().unwrap_or_default();
        let when = match (e["from"].as_str(), e["to"].as_str()) {
            (Some(from), Some(to)) if from != to => format!("{from}-{to}"),
            (Some(from), Some(_)) => from.to_owned(),
            (Some(from), None) if el => format!("από {from}"),
            (Some(from), None) => format!("from {from}"),
            (None, Some(to)) if el => format!("έως {to}"),
            (None, Some(to)) => format!("until {to}"),
            (None, None) if el => "όλη μέρα".into(),
            (None, None) => "all day".into(),
        };
        let place = if text("place").is_empty() { String::new() } else { format!(" ({})", text("place")) };
        format!("{when} {}{place}", text("title"))
    };
    let all: Vec<String> = events.iter().map(one).collect();
    if all.len() == 1 { format!("{day}: {}", all[0]) } else { format!("{day}:\n- {}", all.join("\n- ")) }
}

/// The answer in words; `el`: in Greek.
pub fn answer(el: bool, q: &Quick, result: &Value) -> String {
    let list = result.as_array().map(Vec::as_slice).unwrap_or_default();
    match q.tool {
        CLOCK => {
            let now = result.as_str().unwrap_or_default();
            clock(el, now).unwrap_or_else(|| now.to_owned())
        }
        CALENDAR => agenda(el, q.input["day"].as_str().unwrap_or_default(), list),
        _ => {
            let kind = |k: &str| match k {
                "mobile" => "κινητό",
                "phone" => "τηλέφωνο",
                "work phone" => "τηλέφωνο εργασίας",
                "home phone" => "τηλέφωνο σπιτιού",
                "address" => "διεύθυνση",
                "birthday" => "γενέθλια",
                _ => "email",
            };
            let line = |l: &Value| {
                let text = |i: usize| l[i].as_str().unwrap_or_default();
                format!("{}: {} {}", text(0), if el { kind(text(1)) } else { text(1) }, text(2))
            };
            list.iter().map(line).collect::<Vec<_>>().join("\n")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quick;

    fn asked(text: &str) -> Option<(&'static str, Value)> {
        quick::parse(text).filter(|q| is_one(q.tool)).map(|q| (q.tool, q.input))
    }

    #[test]
    fn questions_about_the_day_are_understood() {
        for said in
            ["what time is it?", "Homer, what's the time", "What’s today’s date?", "τι ώρα είναι;", "Τι μερα ειναι"]
        {
            assert_eq!(asked(said), Some((CLOCK, json!({}))), "{said}");
        }
        for (said, day) in [
            ("what's on tomorrow?", "tomorrow"),
            ("What do I have on Friday?", "friday"),
            ("my calendar", "today"),
            ("show my calendar for monday", "monday"),
            ("τι έχω αύριο;", "tomorrow"),
            ("Τι έχω να κάνω την Τρίτη", "tuesday"),
            ("τι έχω στο ημερολόγιο το Σάββατο;", "saturday"),
        ] {
            assert_eq!(asked(said), Some((CALENDAR, json!({ "day": day }))), "{said}");
        }
    }

    #[test]
    fn questions_about_people_are_understood() {
        for (said, who, what) in [
            ("what is Maria's number?", "Maria", "phone"),
            ("Maria Papa’s email address", "Maria Papa", "email"),
            ("when is Nikos' birthday?", "Nikos", "birthday"),
            ("ποιο είναι το τηλέφωνο της Μαρίας;", "Μαρίας", "phone"),
            ("πότε έχει γενέθλια ο Νίκος", "", ""),
            ("τη διεύθυνση του Νίκου", "Νίκου", "address"),
        ] {
            let want = (!who.is_empty()).then(|| (CONTACT, json!({ "who": who, "what": what })));
            assert_eq!(asked(said), want, "{said}");
        }
    }

    #[test]
    fn the_rest_is_left_to_the_model() {
        for said in [
            "what's on",
            "what's on TV tonight?",
            "what do I have to do to install Firefox?",
            "what is my number?",
            "what is the number?",
            "what is the plural of phone",
            "what time is it in Tokyo?",
            "what is the meaning of the number",
            "what's today's number",
            "email",
            "address",
            "send Maria's number to Nikos",
        ] {
            assert_eq!(asked(said), None, "{said}");
        }
    }

    #[test]
    fn answers_are_sentences_in_both_languages() {
        assert_eq!(clock(false, "Monday 2026-12-28 14:05").unwrap(), "It is 14:05 on Monday 28 December.");
        assert_eq!(clock(true, "Monday 2026-12-28 14:05").unwrap(), "Είναι 14:05, Δευτέρα 28 Δεκεμβρίου.");
        assert!(clock(false, &iliada_bundle::day_and_time()).is_some(), "it is written as it is read");
        assert_eq!(agenda(false, "friday", &[]), "On Friday there is nothing in the calendar on this computer.");
        let events = [
            json!({ "from": null, "to": null, "title": "Trip", "place": "" }),
            json!({ "from": "14:00", "to": "15:00", "title": "Dentist", "place": "Main St" }),
        ];
        assert_eq!(agenda(false, "today", &events), "Today:\n- all day Trip\n- 14:00-15:00 Dentist (Main St)");
        assert_eq!(agenda(true, "tomorrow", &events[1..]), "Αύριο: 14:00-15:00 Dentist (Main St)");
        let found =
            json!([{ "name": "Maria", "details": [["mobile", "694"], ["email", "m@x"], ["work phone", "210"]] }]);
        let q = quick::parse("what is Maria's number?").unwrap();
        let result = Value::from(known(&found, "phone"));
        assert_eq!(answer(false, &q, &result), "Maria: mobile 694\nMaria: work phone 210");
        assert_eq!(answer(true, &q, &result), "Maria: κινητό 694\nMaria: τηλέφωνο εργασίας 210");
        assert!(known(&found, "birthday").is_empty());
    }
}
