//! Small everyday questions: which day Christmas is, how long until the 25th
//! of March, a coin and a dice. Also what to say to "wake me up at 25".

use serde_json::{Value, json};

use crate::lookups::{MONTHS, WEEKDAYS};
use crate::quick::{before, first, is};

/// A date: year, month, day.
type Date = (i64, usize, u32);

/// Days since 1 January 1970.
fn number((y, m, d): Date) -> i64 {
    let (y, m, d) = (if m <= 2 { y - 1 } else { y }, m as i64, i64::from(d));
    let (era, year) = (y.div_euclid(400), y.rem_euclid(400));
    let day = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + year * 365 + year / 4 - year / 100 + day - 719_468
}

fn date(number: i64) -> Date {
    let z = number + 719_468;
    let (era, day) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let m = (5 * day + 2) / 153;
    let d = (day - (153 * m + 2) / 5 + 1) as u32;
    let m = if m < 10 { m + 3 } else { m - 9 };
    (year + era * 400 + i64::from(m <= 2), m as usize, d)
}

/// Easter Sunday, as a day's number. `orthodox`: as Greece keeps it.
fn easter(y: i64, orthodox: bool) -> i64 {
    if orthodox {
        // Meeus, from the Julian calendar: 13 days behind until 2099.
        let (a, b, c) = (y % 4, y % 7, y % 19);
        let d = (19 * c + 15) % 30;
        let e = (2 * a + 4 * b - d + 34) % 7;
        let f = d + e + 114;
        return number((y, (f / 31) as usize, (f % 31 + 1) as u32)) + 13;
    }
    let (a, b, c) = (y % 19, y / 100, y % 100);
    let h = (19 * a + b - b / 4 - (b - (b + 8) / 25 + 1) / 3 + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let f = h + l - 7 * ((a + 11 * h + 22 * l) / 451) + 114;
    number((y, (f / 31) as usize, (f % 31 + 1) as u32))
}

enum On {
    Every(usize, u32),
    /// So many days from Easter.
    Easter(i64, bool),
}

/// What it is called, in English and Greek, how people say it, and when.
const HOLIDAYS: [(&str, &str, &[&str], On); 12] = [
    ("Christmas", "Τα Χριστούγεννα είναι", &["christmas", "christmas day", "xmas", "χριστούγεννα"], On::Every(12, 25)),
    (
        "Christmas Eve",
        "Η παραμονή Χριστουγέννων είναι",
        &["christmas eve", "παραμονή χριστουγέννων"],
        On::Every(12, 24),
    ),
    (
        "New Year's Day",
        "Η Πρωτοχρονιά είναι",
        &["new year's day", "new year", "new year's", "πρωτοχρονιά"],
        On::Every(1, 1),
    ),
    (
        "New Year's Eve",
        "Η παραμονή Πρωτοχρονιάς είναι",
        &["new year's eve", "παραμονή πρωτοχρονιάς"],
        On::Every(12, 31),
    ),
    (
        "Valentine's Day",
        "Του Αγίου Βαλεντίνου είναι",
        &["valentine's day", "valentine's", "αγίου βαλεντίνου"],
        On::Every(2, 14),
    ),
    ("Halloween", "Το Χάλογουιν είναι", &["halloween", "χάλογουιν"], On::Every(10, 31)),
    ("15 August", "Ο Δεκαπενταύγουστος είναι", &["δεκαπενταύγουστος", "δεκαπενταύγουστο"], On::Every(8, 15)),
    ("Easter", "Το Πάσχα είναι", &["easter", "easter sunday"], On::Easter(0, false)),
    ("Orthodox Easter", "Το Πάσχα είναι", &["orthodox easter", "greek easter", "πάσχα"], On::Easter(0, true)),
    ("Good Friday", "Η Μεγάλη Παρασκευή είναι", &["good friday"], On::Easter(-2, false)),
    ("Good Friday", "Η Μεγάλη Παρασκευή είναι", &["μεγάλη παρασκευή"], On::Easter(-2, true)),
    ("Clean Monday", "Η Καθαρά Δευτέρα είναι", &["clean monday", "καθαρά δευτέρα"], On::Easter(-48, true)),
];

const ASKS: [&str; 24] = [
    "what day of the week is",
    "what day is",
    "what date is",
    "which day is",
    "when is",
    "when's",
    "how many days until",
    "how many days till",
    "how many days to",
    "how long until",
    "how long till",
    "days until",
    "days till",
    "τι μέρα είναι",
    "τι μέρα πέφτει",
    "τι μέρα πέφτουν",
    "ποια μέρα είναι",
    "πότε είναι",
    "πότε πέφτει",
    "πότε πέφτουν",
    "πόσες μέρες είναι μέχρι",
    "πόσες μέρες μέχρι",
    "πόσες μέρες θέλουμε για",
    "σε πόσες μέρες είναι",
];

const COIN: [&str; 8] = [
    "flip a coin",
    "toss a coin",
    "flip the coin",
    "heads or tails",
    "ρίξε ένα νόμισμα",
    "ρίξε ένα κέρμα",
    "στρίψε ένα νόμισμα",
    "κορώνα ή γράμματα",
];

const DICE: [&str; 8] = [
    "roll a dice",
    "roll a die",
    "roll the dice",
    "throw a dice",
    "throw the dice",
    "roll dice",
    "ρίξε ένα ζάρι",
    "ρίξε το ζάρι",
];

/// "25 march", "March 25th, 2027", "the 25th of march", "25 Μαρτίου".
fn a_date(text: &str) -> Option<(usize, u32, Option<i64>)> {
    let text = text.replace(',', " ");
    let words: Vec<&str> = text.split_whitespace().filter(|w| !is(w, &["the", "of", "η", "τις", "την"])).collect();
    let month = |w: &str| MONTHS.iter().position(|(en, el)| is(w, &[*en, *el, &en[..3]]));
    let day = |w: &str| {
        let n = w.trim_end_matches(|c: char| c.is_alphabetic());
        let end = &w[n.len()..];
        n.parse::<u32>().ok().filter(|_| end.is_empty() || is(end, &["st", "nd", "rd", "th", "η"]))
    };
    let (d, m, year) = match words.as_slice() {
        [a, b, rest @ ..] if rest.len() <= 1 => match (day(a), month(b)) {
            (Some(d), Some(m)) => (d, m, rest.first()),
            _ => (day(b)?, month(a)?, rest.first()),
        },
        _ => return None,
    };
    let year = match year {
        Some(y) => Some(y.parse::<i64>().ok().filter(|y| (1900..=2099).contains(y))?),
        None => None,
    };
    let there = date(number((year.unwrap_or(2024), m + 1, d))) == (year.unwrap_or(2024), m + 1, d);
    there.then_some((m + 1, d, year))
}

/// "what is the date tomorrow": how many days from today.
fn days_from_today(text: &str) -> Option<i64> {
    const ASKS: [&str; 15] = [
        "what is the date",
        "what's the date",
        "what will the date be",
        "what was the date",
        "what date is",
        "what date is it",
        "what date was",
        "what day is",
        "what day is it",
        "what day was",
        "what day was it",
        "τι μέρα είναι",
        "τι μέρα έχουμε",
        "τι ημερομηνία είναι",
        "τι ημερομηνία έχουμε",
    ];
    const WHOSE: [(&str, i64); 4] = [
        ("what is tomorrow's date", 1),
        ("what's tomorrow's date", 1),
        ("what is yesterday's date", -1),
        ("what was yesterday's date", -1),
    ];
    const THEN: [(&str, i64); 4] = [("tomorrow", 1), ("yesterday", -1), ("αύριο", 1), ("χθες", -1)];
    WHOSE
        .iter()
        .find(|(said, _)| is(text, &[*said]))
        .map(|(_, days)| *days)
        .or_else(|| THEN.iter().find(|(day, _)| before(text, day).is_some_and(|t| is(t, &ASKS))).map(|(_, days)| *days))
}

/// What is asked, as `answer` reads it.
pub fn parse(text: &str) -> Option<Value> {
    if is(text, &COIN) {
        return Some(json!({ "what": "coin" }));
    }
    if is(text, &DICE) {
        return Some(json!({ "what": "dice" }));
    }
    if let Some(days) = days_from_today(text) {
        return Some(json!({ "what": "day", "in": days }));
    }
    let day = first(text, &ASKS)?;
    let day = before(day, "this year").or_else(|| before(day, "φέτος")).unwrap_or(day);
    let bare = first(day, &["τα", "το", "η", "την", "του"]).unwrap_or(day);
    if let Some(i) = HOLIDAYS.iter().position(|(_, _, said, _)| is(day, said) || is(bare, said)) {
        return Some(json!({ "what": "holiday", "which": i }));
    }
    let (m, d, y) = a_date(day)?;
    Some(json!({ "what": "date", "month": m, "day": d, "year": y }))
}

/// "wake me up at 25", "set an alarm for 7:80": what was said for the hour,
/// when no clock shows it. `rest`: what came after "wake me up".
pub fn no_such_hour(rest: &str) -> Option<&str> {
    let at = first(rest, &["at", "στις", "για τις"]).unwrap_or(rest);
    let time = first(at, &["tomorrow at", "αύριο στις"]).unwrap_or(at).split_whitespace().next()?;
    let (h, m) = time.split_once([':', '.']).unwrap_or((time, "0"));
    let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    (h > 23 || m > 59).then_some(time)
}

/// By chance: one of `n`.
fn one_of(n: u64) -> u64 {
    use std::hash::{BuildHasher, Hasher};
    // Keys the system picks at random, anew each time.
    std::hash::RandomState::new().build_hasher().finish() % n
}

pub fn look(input: &Value) -> Value {
    match input["what"].as_str() {
        Some("coin") => json!(one_of(2)),
        Some("dice") => json!(one_of(6) + 1),
        _ => json!(iliada_bundle::day_and_time()),
    }
}

fn today(now: &str) -> Option<i64> {
    let mut date = now.split(' ').nth(1)?.split('-');
    Some(number((date.next()?.parse().ok()?, date.next()?.parse().ok()?, date.next()?.parse().ok()?)))
}

/// "Thursday 25 March", with the year when it is not this one.
fn named(el: bool, day: i64, today: i64) -> String {
    let (y, m, d) = date(day);
    let weekday = WEEKDAYS[(day + 3).rem_euclid(7) as usize];
    let year = if y == date(today).0 { String::new() } else { format!(" {y}") };
    let (weekday, month) = if el { (weekday.1, MONTHS[m - 1].1) } else { (weekday.0, MONTHS[m - 1].0) };
    format!("{weekday} {d} {month}{year}")
}

/// Which day it is and how long until then, after `subject`.
fn on(el: bool, subject: &str, is: i64, today: i64) -> String {
    let day = named(el, is, today);
    match (is - today, el) {
        (0, false) => format!("{subject} is today, {day}."),
        (0, true) => format!("{subject} σήμερα, {day}."),
        (1, false) => format!("{subject} is tomorrow, {day}."),
        (1, true) => format!("{subject} αύριο, {day}."),
        (n, false) if n > 0 => format!("{subject} is on {day}, in {n} days."),
        (n, true) if n > 0 => format!("{subject} {day}, σε {n} ημέρες."),
        (_, false) => format!("{subject} was on {day}."),
        (_, true) => format!("{} {day}.", subject.replace("είναι", "ήταν").replace("Είναι", "Ήταν")),
    }
}

pub fn answer(el: bool, input: &Value, result: &Value) -> String {
    let n = result.as_u64().unwrap_or_default();
    match (input["what"].as_str().unwrap_or_default(), el) {
        ("coin", false) => return if n == 0 { "Heads." } else { "Tails." }.into(),
        ("coin", true) => return if n == 0 { "Κορώνα." } else { "Γράμματα." }.into(),
        ("dice", false) => return format!("You rolled {n}."),
        ("dice", true) => return format!("Έφερε {n}."),
        ("hour", false) => {
            return format!(
                "There is no {} on the clock. Say an hour like 7 or 19:30.",
                input["said"].as_str().unwrap_or_default()
            );
        }
        ("hour", true) => {
            return format!(
                "Δεν υπάρχει ώρα {}. Πείτε μια ώρα όπως 7 ή 19:30.",
                input["said"].as_str().unwrap_or_default()
            );
        }
        _ => {}
    }
    let Some(today) = result.as_str().and_then(today) else { return String::new() };
    if input["what"] == "day" {
        let days = input["in"].as_i64().unwrap_or_default();
        let day = named(el, today + days, today);
        return match (days > 0, el) {
            (true, false) => format!("Tomorrow is {day}."),
            (true, true) => format!("Αύριο είναι {day}."),
            (false, false) => format!("Yesterday was {day}."),
            (false, true) => format!("Χθες ήταν {day}."),
        };
    }
    let year = date(today).0;
    // The next one: this year's may be over.
    let next = |of: &dyn Fn(i64) -> i64| if of(year) < today { of(year + 1) } else { of(year) };
    if input["what"] == "holiday" {
        let which = input["which"].as_u64().unwrap_or_default() as usize;
        let Some((en, greek, _, when)) = HOLIDAYS.get(which) else { return String::new() };
        let day = match when {
            On::Every(m, d) => next(&|y| number((y, *m, *d))),
            On::Easter(after, orthodox) => next(&|y| easter(y, *orthodox) + after),
        };
        return on(el, if el { greek } else { en }, day, today);
    }
    let of = |key: &str| input[key].as_i64().unwrap_or(1);
    let (m, d) = (of("month") as usize, of("day") as u32);
    let day = match input["year"].as_i64() {
        Some(y) => number((y, m, d)),
        // 29 February waits for a year that has one.
        None => (year..year + 9)
            .map(|y| (y, m, d))
            .filter(|&at| date(number(at)) == at)
            .map(number)
            .find(|&n| n >= today)
            .unwrap_or(today),
    };
    on(el, if el { "Είναι" } else { "That" }, day, today)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "Thursday 2026-12-31 00:10";

    fn said(el: bool, text: &str) -> Option<String> {
        Some(answer(el, &parse(text)?, &json!(NOW)))
    }

    #[test]
    fn days_are_counted_right() {
        assert_eq!((number((1970, 1, 1)), number((2000, 3, 1))), (0, 11_017));
        for n in (-40_000..60_000).step_by(37) {
            assert_eq!(number(date(n)), n);
        }
        for (y, west, orthodox) in [
            (2024, (2024, 3, 31), (2024, 5, 5)),
            (2025, (2025, 4, 20), (2025, 4, 20)),
            (2026, (2026, 4, 5), (2026, 4, 12)),
            (2027, (2027, 3, 28), (2027, 5, 2)),
            (2038, (2038, 4, 25), (2038, 4, 25)),
        ] {
            assert_eq!((date(easter(y, false)), date(easter(y, true))), (west, orthodox));
        }
    }

    #[test]
    fn it_says_which_day_a_holiday_is() {
        for (text, words) in [
            ("what day is christmas", "Christmas is on Saturday 25 December 2027, in 359 days."),
            ("when is Easter", "Easter is on Sunday 28 March 2027, in 87 days."),
            ("how many days until new year's day", "New Year's Day is tomorrow, Friday 1 January 2027."),
            ("when is new year's eve", "New Year's Eve is today, Thursday 31 December."),
            ("what day is 25 march", "That is on Thursday 25 March 2027, in 84 days."),
            ("what day is the 25th of March", "That is on Thursday 25 March 2027, in 84 days."),
            ("what day of the week is march 25, 2020", "That was on Wednesday 25 March 2020."),
            ("what is the date tomorrow", "Tomorrow is Friday 1 January 2027."),
            ("what's tomorrow's date", "Tomorrow is Friday 1 January 2027."),
            ("what day was yesterday", "Yesterday was Wednesday 30 December."),
            ("when is 29 february", "That is on Tuesday 29 February 2028, in 425 days."),
        ] {
            assert_eq!(said(false, text).as_deref(), Some(words), "{text}");
        }
        for (text, words) in [
            ("πότε είναι το Πάσχα", "Το Πάσχα είναι Κυριακή 2 Μαΐου 2027, σε 122 ημέρες."),
            ("πόσες μέρες μέχρι τα Χριστούγεννα", "Τα Χριστούγεννα είναι Σάββατο 25 Δεκεμβρίου 2027, σε 359 ημέρες."),
            ("τι μέρα είναι αύριο", "Αύριο είναι Παρασκευή 1 Ιανουαρίου 2027."),
            ("τι μέρα πέφτει η 25η Μαρτίου", "Είναι Πέμπτη 25 Μαρτίου 2027, σε 84 ημέρες."),
        ] {
            assert_eq!(said(true, text).as_deref(), Some(words), "{text}");
        }
    }

    #[test]
    fn other_questions_are_left_alone() {
        for text in ["when is the dentist", "what day is it", "when is 31 february", "when is the match", "when is may"]
        {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn a_coin_and_a_dice_fall_on_every_side() {
        let sides = |text: &str| {
            let asked = parse(text).unwrap();
            (0..400).map(|_| look(&asked).as_u64().unwrap()).collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(sides("flip a coin").into_iter().collect::<Vec<_>>(), [0, 1]);
        assert_eq!(sides("roll a dice").into_iter().collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6]);
        assert_eq!(answer(true, &json!({ "what": "coin" }), &json!(1)), "Γράμματα.");
    }

    #[test]
    fn an_hour_no_clock_shows_is_noticed() {
        assert_eq!(no_such_hour("at 25"), Some("25"));
        assert_eq!(no_such_hour("7:80"), Some("7:80"));
        assert_eq!(no_such_hour("tomorrow at 24"), Some("24"));
        for fine in ["at 7", "at 23:59", "in 90 minutes", "tomorrow", ""] {
            assert_eq!(no_such_hour(fine), None, "{fine}");
        }
    }
}
