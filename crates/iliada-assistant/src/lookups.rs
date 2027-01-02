//! Plain questions this computer can answer by itself, at once: what time it
//! is, what is on in the calendar, someone's phone number, what is
//! playing; reminders, the songs and videos that are here, and the dock, the
//! clock and the style. Like the rest of `quick.rs` they work without a model
//! and nothing leaves the computer.

use anyhow::{Context, Result, bail, ensure};
use iliada_types::hours::Hours;
use iliada_types::lang::either;
use iliada_types::say;
use serde_json::{Value, json};

use crate::quick::{Quick, after, before, first, is};
use crate::{about, everyday};

const CLOCK: &str = "look_at_clock";
const CALENDAR: &str = "look_at_calendar";
const CONTACT: &str = "look_up_contact";
const REMIND: &str = "set_reminder";
const ADD: &str = "add_to_calendar";
const PLAY: &str = "play_file";
const PLAYING: &str = "look_what_plays";
const SETTING: &str = "change_setting";
const SPACE: &str = "look_at_space";
const FIND: &str = "find_file";
const BATTERY: &str = "look_at_battery";
const SUM: &str = "work_out";
const STOP_TIMER: &str = "stop_timer";
const RINGING: &str = "look_at_alarms";
const COMPUTER: &str = "look_at_computer";
const EVERYDAY: &str = "answer_at_once";

pub fn is_one(tool: &str) -> bool {
    [
        CLOCK, CALENDAR, CONTACT, REMIND, ADD, PLAY, PLAYING, SETTING, SPACE, FIND, BATTERY, SUM, STOP_TIMER, RINGING,
        COMPUTER, EVERYDAY,
    ]
    .contains(&tool)
}

pub fn describe(tool: &str, input: &Value) -> Option<&'static str> {
    let what = input["what"].as_str().unwrap_or_default();
    let (en, el) = match tool {
        REMIND if is_alarm(what) => ("Set an alarm", "Ρύθμιση ξυπνητηριού"),
        REMIND if timer_for(what).is_some() => ("Set a timer", "Ρύθμιση χρονομέτρου"),
        ADD => ("Put it in the calendar", "Προσθήκη στο ημερολόγιο"),
        COMPUTER if what == "help" => ("Look what Homer can do", "Τι μπορεί να κάνει ο Όμηρος"),
        CLOCK => ("Look at the clock", "Ματιά στο ρολόι"),
        CALENDAR => ("Look in the calendar", "Ματιά στο ημερολόγιο"),
        CONTACT => ("Look in the contacts", "Ματιά στις επαφές"),
        REMIND => ("Set a reminder", "Ρύθμιση υπενθύμισης"),
        PLAY => ("Find it in the music and videos", "Αναζήτηση στη μουσική και στα βίντεο"),
        PLAYING => ("Look what is playing", "Τι παίζει τώρα"),
        SETTING => ("Change it in Settings", "Αλλαγή στις Ρυθμίσεις"),
        SPACE => ("Look how much space is left", "Πόσος χώρος μένει"),
        FIND => ("Look in your files", "Αναζήτηση στα αρχεία σας"),
        BATTERY => ("Look at the battery", "Ματιά στην μπαταρία"),
        SUM => ("Work it out", "Υπολογισμός"),
        STOP_TIMER => ("Turn it off", "Διακοπή"),
        RINGING => ("Look what will ring", "Τι θα χτυπήσει"),
        COMPUTER => ("Look at this computer", "Ματιά στον υπολογιστή"),
        EVERYDAY if what == "coin" => ("Flip a coin", "Κορώνα ή γράμματα"),
        EVERYDAY if what == "dice" => ("Roll a dice", "Ρίξιμο ζαριού"),
        EVERYDAY if what == "hour" => ("Look at the clock", "Ματιά στο ρολόι"),
        EVERYDAY => ("Look at the days of the year", "Ματιά στις μέρες του χρόνου"),
        _ => return None,
    };
    Some(either(en, el))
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
const MY_CALENDAR: [&str; 16] = [
    "show me my calendar",
    "show me the calendar",
    "show me my schedule",
    "show my schedule",
    "what's my schedule",
    "what is my schedule",
    "my schedule",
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
    // "the phone number of Maria", not "the address of the museum".
    let of = || {
        let t = first(t, &["the"])?;
        let (rest, what) = ASKED.iter().find_map(|(said, what)| Some((after(t, said)?, *what)))?;
        let who = first(rest, &["of", "for"])?;
        first(who, &["the", "a", "an", "my", "our"]).is_none().then(|| (who.to_owned(), what))
    };
    let greek = || {
        let t = first(t, &["ποιο είναι", "ποια είναι", "πότε είναι", "πότε έχει", "πες μου", "δώσε μου"]).unwrap_or(t);
        let t = first(t, &["το", "τη", "την", "τα"]).unwrap_or(t);
        let (rest, what) = ASKED_IN_GREEK.iter().find_map(|(said, what)| Some((after(t, said)?, *what)))?;
        Some((first(rest, &["του", "της"])?.to_owned(), what))
    };
    let (who, what) = english().or_else(of).or_else(greek)?;
    let words = who.split_whitespace().count();
    let name = |w: &str| w.chars().all(|c| c.is_alphabetic() || matches!(c, '-' | '.' | '\''));
    let other = is(&who, &["today", "it", "who", "what", "this", "that", "company", "someone"]);
    ((1..=3).contains(&words) && who.split_whitespace().all(name) && !other).then_some((who, what))
}

/// "17:00", "5 pm", "9.30 am" → "17:00". A bare "5" could be either half of
/// the day: that is for the model to ask.
fn hour(text: &str) -> Option<String> {
    if is(text, &["noon", "midday", "το μεσημέρι"]) {
        return Some("12:00".into());
    }
    // "9 in the morning"
    let part = [
        ("in the morning", " am"),
        ("in the afternoon", " pm"),
        ("in the evening", " pm"),
        ("το πρωί", " am"),
        ("το απόγευμα", " pm"),
    ];
    let said = part.iter().find_map(|(said, half)| Some(format!("{}{half}", before(text.trim(), said)?)));
    let low = said.as_deref().unwrap_or(text).trim().to_lowercase().replace('.', ":");
    let half = [("am", 0), ("a:m", 0), ("π:μ", 0), ("πμ", 0), ("pm", 12), ("p:m", 12), ("μ:μ", 12), ("μμ", 12)]
        .iter()
        .find_map(|(e, more)| Some((low.trim_end_matches(':').strip_suffix(e)?.trim(), *more)));
    let (digits, more) = half.unwrap_or((&low, 24));
    let (h, m) = match digits.split_once(':') {
        Some((h, m)) if m.len() == 2 => (h, m.parse::<u32>().ok()?),
        None if more != 24 => (digits, 0),
        _ => return None,
    };
    let h: u32 = h.parse().ok()?;
    let h = match more {
        24 => h,
        _ if !(1..=12).contains(&h) => return None,
        more => h % 12 + more,
    };
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

/// "tomorrow at 9": nobody means 21:00, nor 2:00 with "on Friday at 2". At 6
/// and 7 either is likely. The answer says which it was.
fn likely_hour(text: &str) -> Option<String> {
    match text.trim().parse::<u32>().ok()? {
        h @ 8..=12 => Some(format!("{h:02}:00")),
        h @ 1..=5 => Some(format!("{}:00", h + 12)),
        _ => None,
    }
}

/// How long: "20 minutes", "half an hour", "1 hour and 30 minutes", "an hour
/// and a half". As the calendar reads it: "in 90 minutes".
fn span(text: &str) -> Option<String> {
    const DAY: u32 = 24 * 60 * 60;
    let units = [
        (1, &["second", "seconds", "sec", "secs", "δευτερόλεπτο", "δευτερόλεπτα"][..]),
        (60, &["minute", "minutes", "min", "mins", "λεπτό", "λεπτά"][..]),
        (60 * 60, &["hour", "hours", "ώρα", "ώρες"][..]),
        (DAY, &["day", "days", "μέρα", "μέρες"][..]),
    ];
    let unit = |said: &str| units.iter().find(|(_, names)| is(said, names)).map(|(long, _)| *long);
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut left = words.as_slice();
    // Each part is of a smaller unit than the one before.
    let (mut all, mut last) = (0u32, u32::MAX);
    while !left.is_empty() {
        let half = |w: &str| is(w, &["half", "μισή", "μισό"]);
        let (long, rest) = match left {
            // "an hour and a half"
            ["and", "a", h, rest @ ..] | ["and" | "και", h, rest @ ..] if last < DAY && last > 1 && half(h) => {
                all += last / 2;
                last = 1;
                left = rest;
                continue;
            }
            ["and" | "και", rest @ ..] if last < u32::MAX && !rest.is_empty() => {
                left = rest;
                continue;
            }
            [h, "an" | "a", said, rest @ ..] | [h, said, rest @ ..] if half(h) => {
                let long = unit(said).filter(|long| (60..DAY).contains(long))?;
                (long / 2, rest)
            }
            [n, said, rest @ ..] => {
                let long = unit(said)?;
                let n = match *n {
                    n if is(n, &["a", "an", "one", "μία", "ένα"]) => 1,
                    n => n.parse::<u32>().ok().filter(|n| (1..=1000).contains(n))?,
                };
                if long >= last {
                    return None;
                }
                last = long;
                (n * long, rest)
            }
            _ => return None,
        };
        all += long;
        left = rest;
    }
    let days = words.last().and_then(|w| unit(w)) == Some(DAY);
    let (n, unit) = match all {
        0 => return None,
        s if days => (s / DAY, "days"),
        s if s % 3600 == 0 => (s / 3600, "hours"),
        s if s % 60 == 0 => (s / 60, "minutes"),
        s => (s, "seconds"),
    };
    (n <= 1000).then(|| format!("in {n} {unit}"))
}

/// When, as the calendar reads it: "in 20 minutes", "tomorrow at 9:00".
fn moment(text: &str) -> Option<String> {
    let text = text.trim();
    if let Some(rest) = first(text, &["in", "σε"]) {
        return span(rest);
    }
    // The next one. "Tomorrow at midnight" may be either end of the day.
    if is(first(text, &["at"]).unwrap_or(text), &["midnight", "τα μεσάνυχτα", "μεσάνυχτα"]) {
        return Some("00:00".into());
    }
    let at = |t: &str| hour(first(t, &["at", "στις", "στη"]).unwrap_or(t));
    if let Some(hour) = at(text) {
        return Some(hour);
    }
    if let Some(day) = day(text) {
        return Some(day.to_owned());
    }
    // "tomorrow at 9:00", "την Τρίτη στις 9:00"
    text.char_indices().filter(|(_, c)| *c == ' ').find_map(|(i, _)| {
        let day = day(&text[..i]).filter(|_| !is(&text[..i], &["on"]))?;
        let time = &text[i + 1..];
        let likely = || likely_hour(first(time, &["at", "στις", "στη"])?).filter(|_| day != "today");
        Some(format!("{day} {}", at(time).or_else(likely)?))
    })
}

/// "remind me in 20 minutes to call mum", "remind me to call mum at 17:00".
fn reminder(text: &str) -> Option<(String, String)> {
    let t = first(text, &["remind me", "θύμισέ μου", "θύμισε μου", "υπενθύμισέ μου", "να μου θυμίσεις"])?;
    let to = ["to", "about", "να", "για"];
    let what = |w: &str| {
        let w = w.trim().trim_matches(',').trim();
        let mut c = w.chars();
        // "it": what that is, only the conversation knows.
        let last = w.rsplit(' ').next().unwrap_or(w);
        let vague = is(last, &["it", "this", "that", "them", "αυτό", "αυτά"]);
        (!vague).then(|| c.next().map(|f| f.to_uppercase().chain(c).collect::<String>())).flatten()
    };
    let spaces: Vec<usize> = t.char_indices().filter(|(_, c)| *c == ' ').map(|(i, _)| i).collect();
    // The time first…
    let early = spaces.iter().find_map(|i| {
        let when = moment(t[..*i].trim_end_matches(','))?;
        Some((what(first(&t[*i + 1..], &to)?)?, when))
    });
    // … or last: from the left, so all of "tomorrow at 9:00" is the time.
    let late = || {
        let t = first(t, &to)?;
        let spaces = t.char_indices().filter(|(_, c)| *c == ' ').map(|(i, _)| i);
        let (i, when) = spaces.into_iter().find_map(|i| Some((i, moment(&t[i + 1..])?)))?;
        Some((what(&t[..i])?, when))
    };
    early.or_else(late)
}

/// "set a timer for 10 minutes", "start a 10 minute timer for the eggs": a
/// reminder that far ahead.
fn timer(text: &str) -> Option<(String, String)> {
    let start = ["set", "start", "put", "βάλε", "ξεκίνα"];
    let t = first(text, &start).unwrap_or(text);
    let t = first(t, &["a", "an", "ένα"]).filter(|rest| !rest.is_empty()).unwrap_or(t);
    let (name, rest) = if let Some(rest) = first(t, &["timer", "χρονόμετρο"]) {
        (&t[..t.len() - rest.len()], rest)
    } else {
        // "10 minute timer", "10-minute timer for the eggs"
        let i = t.to_ascii_lowercase().find(" timer")?;
        let after = &t[i + " timer".len()..];
        if !after.is_empty() && !after.starts_with(' ') {
            return None;
        }
        return timed("Timer", &t[..i].replace('-', " "), after);
    };
    let name = if is(name.trim(), &["χρονόμετρο"]) { "Χρονόμετρο" } else { "Timer" };
    let rest = first(rest, &["for", "of", "για"]).unwrap_or(rest);
    // "10 minutes for the eggs": the longest start that says how long
    let mut ends = rest.char_indices().filter(|(_, c)| *c == ' ').map(|(i, _)| i).chain([rest.len()]);
    let end = ends.rfind(|i| span(&rest[..*i]).is_some())?;
    timed(name, &rest[..end], &rest[end..])
}

/// What it is called ("Alarm") and the words after it.
fn alarm_words(text: &str) -> Option<(&'static str, &str)> {
    let wake = ["wake me up", "wake me", "ξύπνησέ με", "ξύπνα με", "να με ξυπνήσεις"];
    let set = ["set", "put", "add", "βάλε"];
    let (name, rest) = if let Some(rest) = first(text, &wake) {
        (if text.is_ascii() { "Alarm" } else { "Ξυπνητήρι" }, rest)
    } else {
        let t = first(text, &set).unwrap_or(text);
        let t = first(t, &["an", "the", "my", "a", "ένα", "το"]).unwrap_or(t);
        match (first(t, &["alarm"]), first(t, &["ξυπνητήρι"])) {
            (Some(rest), _) => ("Alarm", rest),
            (_, Some(rest)) => ("Ξυπνητήρι", rest),
            _ => return None,
        }
    };
    Some((name, first(rest, &["for", "για τις", "για τη", "για"]).unwrap_or(rest).trim()))
}

/// "wake me up at 7", "set an alarm for 7:30 tomorrow". At 1 to 11 alone,
/// the morning is meant; the answer says so.
fn alarm(text: &str) -> Option<(String, String)> {
    let (name, rest) = alarm_words(text)?;
    // "7 tomorrow", "tomorrow morning at 7"
    let tomorrow = ["tomorrow morning", "tomorrow", "αύριο το πρωί", "αύριο"];
    let when = match (first(rest, &tomorrow), tomorrow.iter().find_map(|t| before(rest, t))) {
        (Some(time), _) if !time.is_empty() => format!("tomorrow {time}"),
        (_, Some(time)) if !time.is_empty() => format!("tomorrow {time}"),
        _ => rest.to_owned(),
    };
    let last = when.rsplit(' ').next().unwrap_or_default();
    let morning = last.parse::<u32>().is_ok_and(|h| (1..=11).contains(&h));
    let when = moment(&if morning { format!("{when}:00") } else { when })?;
    // A day alone says no hour.
    (when.contains(':') || when.starts_with("in ") && !when.ends_with("days")).then(|| (name.to_owned(), when))
}

/// "add dentist tomorrow at 9", "put lunch with Maria in my calendar for
/// Friday at 13:00". Without the word calendar it takes a day and an hour:
/// "add milk tomorrow" may be for a shopping list.
fn event(text: &str) -> Option<(String, String)> {
    const MINE: [&str; 9] = [
        "to my calendar",
        "in my calendar",
        "on my calendar",
        "to the calendar",
        "in the calendar",
        "on the calendar",
        "στο ημερολόγιό μου",
        "στο ημερολόγιο",
        "to calendar",
    ];
    let planned = first(text, &["schedule", "προγραμμάτισε"]);
    let t = planned.or_else(|| first(text, &["add", "put", "πρόσθεσε", "βάλε"]))?;
    let spaces = |t: &str| t.char_indices().filter(|(_, c)| *c == ' ').map(|(i, _)| i).collect::<Vec<_>>();
    // The words around the calendar's name.
    let named = spaces(t).into_iter().find_map(|i| Some(format!("{} {}", &t[..i], first(&t[i + 1..], &MINE)?)));
    let calendar = planned.is_some() || named.is_some();
    let t = named.as_deref().unwrap_or(t).trim();
    let (i, when) = spaces(t).into_iter().find_map(|i| Some((i, moment(&t[i + 1..])?)))?;
    let on_a_day = !when.starts_with("in ") && !when.starts_with(|c: char| c.is_ascii_digit());
    if !calendar && !(on_a_day && when.contains(':')) {
        return None;
    }
    let what = t[..i].trim().trim_end_matches(',');
    let what = first(what, &["a", "an", "the", "ένα", "μια", "μία"]).unwrap_or(what);
    // These are something else, or only the conversation knows what.
    let other = ["alarm", "timer", "reminder", "ξυπνητήρι", "χρονόμετρο", "υπενθύμιση", "it", "this", "that", "αυτό"];
    if first(what, &other).is_some() {
        return None;
    }
    let mut c = what.chars();
    Some((c.next()?.to_uppercase().chain(c).collect(), when))
}

fn timed(name: &str, long: &str, what: &str) -> Option<(String, String)> {
    let when = span(long).filter(|w| !w.ends_with("days"))?;
    let what = what.trim();
    if what.is_empty() {
        return Some((name.to_owned(), when));
    }
    let what = first(what, &["for", "to", "για", "να"])?;
    Some((format!("{name}: {what}"), when))
}

const WHICH_ALARMS: [&str; 19] = [
    "what alarms do i have",
    "which alarms do i have",
    "what alarms are set",
    "which alarms are set",
    "do i have an alarm",
    "do i have any alarms",
    "is there an alarm",
    "is my alarm set",
    "is an alarm set",
    "when is my alarm",
    "when is the alarm",
    "what time is my alarm",
    "show my alarms",
    "my alarms",
    "alarms",
    "τι ξυπνητήρια έχω",
    "έχω ξυπνητήρι",
    "τι ώρα είναι το ξυπνητήρι",
    "ξυπνητήρια",
];
const WHICH_TIMERS: [&str; 21] = [
    "how long is left on the timer",
    "how long is left on my timer",
    "how much time is left on the timer",
    "how much time is left on my timer",
    "how much longer on the timer",
    "time left on the timer",
    "how long is left",
    "how much time is left",
    "when does the timer ring",
    "when does the timer end",
    "what timers do i have",
    "what timers are set",
    "which timers are set",
    "what timers are running",
    "do i have a timer",
    "is there a timer",
    "timers",
    "πόση ώρα μένει",
    "πόση ώρα έμεινε",
    "πόσος χρόνος μένει",
    "πόσος χρόνος έμεινε",
];
const WHAT_PLAYS: [&str; 12] = [
    "what's playing",
    "what is playing",
    "what song is this",
    "what song is playing",
    "which song is this",
    "what's this song",
    "what is this song",
    "what am i listening to",
    "τι παίζει",
    "ποιο τραγούδι είναι αυτό",
    "ποιο τραγούδι παίζει",
    "τι ακούω",
];

/// "play Waterloo by ABBA": what of the person's own to play. Whether it is
/// there shows when it is looked for.
fn to_play(text: &str) -> Option<&str> {
    let what = first(text, &["play", "παίξε μου", "παίξε"])?;
    // "something by Bach", "some music", "a game": the choice is not made yet.
    let open =
        first(what, &["a", "an", "some", "something", "any", "anything", "κάτι", "κάποιο", "ένα", "μια"]).is_some();
    let other = open || is(what, &["it", "this", "that", "music", "μουσική", "αυτό"]);
    let plain = !crate::quick::has_another_step(what) && crate::quick::media(text).is_none();
    let words = what.split_whitespace().count();
    (!other && plain && (1..=10).contains(&words)).then_some(what)
}

const SPACE_LEFT: [&str; 20] = [
    "how much space is left",
    "how much space is free",
    "how much space do i have",
    "how much space do i have left",
    "how much free space do i have",
    "how much disk space is left",
    "how much disk space is free",
    "how much disk space do i have",
    "how much disk space do i have left",
    "how much storage is left",
    "how much storage do i have",
    "how much storage do i have left",
    "is my disk full",
    "is the disk full",
    "disk space",
    "free space",
    "πόσος χώρος μένει",
    "πόσος χώρος έμεινε",
    "πόσο χώρο έχω",
    "πόσος ελεύθερος χώρος υπάρχει",
];

/// "what is 15 percent of 80", "5 miles in km", "12 * 3", as the calculator
/// in Search takes them.
fn to_work_out(text: &str) -> Option<String> {
    const ASKS: [&str; 10] = [
        "calculate",
        "work out",
        "what is",
        "what's",
        "how much is",
        "convert",
        "υπολόγισε",
        "πόσο κάνει",
        "πόσο είναι",
        "μετάτρεψε",
    ];
    const WORDS: [(&str, &str); 17] = [
        (" percent of ", "% of "),
        (" τοις εκατό του ", "% of "),
        ("% του ", "% of "),
        (" multiplied by ", " * "),
        (" times ", " * "),
        (" επί ", " * "),
        (" x ", " * "),
        ("×", "*"),
        (" divided by ", " / "),
        (" διά ", " / "),
        ("÷", "/"),
        (" plus ", " + "),
        (" συν ", " + "),
        (" minus ", " - "),
        (" μείον ", " - "),
        (" σε ", " in "),
        ("−", "-"),
    ];
    let mut sum = first(text, &ASKS).unwrap_or(text).trim().to_lowercase();
    for (said, sign) in WORDS {
        sum = sum.replace(said, sign);
    }
    if !sum.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '(' | '-' | '.')) {
        return None;
    }
    let bare = sum.replace("% of ", "*");
    let sums = bare.chars().all(|c| c.is_ascii_digit() || " .,+-*/^()%".contains(c))
        && (bare.contains(['+', '*', '/', '^']) || bare.contains(" - "));
    // A number, its unit, "in" or "to", and the other unit.
    let words: Vec<&str> = sum.split_whitespace().collect();
    let number = words[0].chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ','));
    let to = words.iter().position(|w| matches!(*w, "in" | "to"));
    let converts = number && to.is_some_and(|i| (2..=3).contains(&i) && (1..=2).contains(&(words.len() - i - 1)));
    (sums || converts).then_some(sum)
}

const BATTERY_LEFT: [&str; 16] = [
    "battery",
    "battery level",
    "battery status",
    "battery percentage",
    "how much battery is left",
    "how much battery do i have",
    "how much battery do i have left",
    "how is the battery",
    "how's the battery",
    "what's my battery",
    "what's the battery level",
    "is it charging",
    "μπαταρία",
    "πόση μπαταρία έχω",
    "πόση μπαταρία μένει",
    "πόση μπαταρία έμεινε",
];

/// "find my letter", "where is the file budget": part of a file's name.
/// Whether there is one shows when it is looked for.
fn to_find(text: &str) -> Option<&str> {
    let file = ["file called", "file named", "file", "files", "folder", "document", "αρχείο", "αρχεία", "φάκελο"];
    let mine = ["my", "the", "το", "τα", "τον", "την"];
    let (what, sure) = match first(text, &["find", "βρες μου", "βρες"]) {
        Some(what) => (what, true),
        // "where is my phone" is no file: it has to say so.
        None => (first(text, &["where is", "where's", "where are", "πού είναι"])?, false),
    };
    let what = first(what, &mine).unwrap_or(what);
    let named = first(what, &file).or_else(|| before(what, "file")).or_else(|| before(what, "folder"));
    let what = named.or(sure.then_some(what))?;
    let what = what.trim_matches(['"', '“', '”', '«', '»', ' ']);
    // "a recipe", "out who won", "me a hotel": not a name.
    let open = ["a", "an", "some", "any", "all", "me", "out", "someone", "something", "ένα", "μια", "κάτι", "όλα"];
    let other = first(what, &open).is_some() || is(what, &["it", "this", "that", "them", "file", "files", "αυτό"]);
    // "flights to Rome", "the best phone under 200" are for the web.
    let asks = what.split_whitespace().any(|w| {
        is(
            w,
            &["to", "in", "for", "from", "under", "near", "with", "about", "that", "best", "για", "στο", "στη", "στην"],
        )
    });
    let words = what.split_whitespace().count();
    (!other && !asks && !crate::quick::has_another_step(what) && (1..=4).contains(&words)).then_some(what)
}

/// The dock, the clock, the style and the accent colour: the words of
/// `iliada-control settings`.
fn setting(text: &str) -> Option<[&'static str; 2]> {
    const SAID: [(&[&str], [&str; 2]); 11] = [
        (
            &[
                "hide the dock",
                "auto-hide the dock",
                "autohide the dock",
                "hide the taskbar",
                "κρύψε το dock",
                "κρύψε τη μπάρα εφαρμογών",
                "κρύψε την μπάρα εφαρμογών",
            ],
            ["dock", "hide"],
        ),
        (
            &[
                "show the dock",
                "always show the dock",
                "don't hide the dock",
                "show the taskbar",
                "εμφάνισε το dock",
                "δείξε το dock",
                "εμφάνισε τη μπάρα εφαρμογών",
                "εμφάνισε την μπάρα εφαρμογών",
                "δείξε τη μπάρα εφαρμογών",
                "δείξε την μπάρα εφαρμογών",
            ],
            ["dock", "show"],
        ),
        (
            &[
                "make the dock bigger",
                "make the dock larger",
                "bigger dock",
                "κάνε το dock μεγαλύτερο",
                "κάνε τη μπάρα εφαρμογών μεγαλύτερη",
                "κάνε την μπάρα εφαρμογών μεγαλύτερη",
            ],
            ["dock", "bigger"],
        ),
        (
            &[
                "make the dock smaller",
                "smaller dock",
                "κάνε το dock μικρότερο",
                "κάνε τη μπάρα εφαρμογών μικρότερη",
                "κάνε την μπάρα εφαρμογών μικρότερη",
            ],
            ["dock", "smaller"],
        ),
        (&["24 hour clock", "24-hour clock", "24 hour time", "24-hour time", "24ωρο ρολόι"], ["clock", "24"]),
        (&["12 hour clock", "12-hour clock", "12 hour time", "12-hour time", "12ωρο ρολόι"], ["clock", "12"]),
        (&["show seconds", "show the seconds", "δείξε τα δευτερόλεπτα"], ["clock", "seconds"]),
        (&["hide seconds", "hide the seconds", "κρύψε τα δευτερόλεπτα"], ["clock", "no-seconds"]),
        (&["mac style", "mac look", "look like a mac", "στυλ mac"], ["style", "mac"]),
        (
            &["classic style", "windows style", "look like windows", "κλασικό στυλ", "στυλ windows"],
            ["style", "classic"],
        ),
        (&["iliada style", "στυλ iliada"], ["style", "iliada"]),
    ];
    const COLOURS: [(&str, &str, &str); 11] = [
        ("blue", "μπλε", "blue"),
        ("indigo", "λουλακί", "indigo"),
        ("purple", "μωβ", "purple"),
        ("pink", "ροζ", "pink"),
        ("red", "κόκκινο", "red"),
        ("orange", "πορτοκαλί", "orange"),
        ("yellow", "κίτρινο", "yellow"),
        ("green", "πράσινο", "green"),
        ("grey", "γκρι", "grey"),
        ("gray", "γκρίζο", "grey"),
        ("default", "προεπιλεγμένο", "default"),
    ];
    let start = ["use", "switch to", "change to", "set", "turn on", "make it", "make the desktop", "βάλε", "άλλαξε σε"];
    let rest = first(text, &start).unwrap_or(text);
    let rest = after(rest, "the").or_else(|| after(rest, "a")).unwrap_or(rest);
    if let Some((_, what)) = SAID.iter().find(|(said, _)| is(text, said) || is(rest, said)) {
        return Some(*what);
    }
    let to_style = [
        "change the style to",
        "set the style to",
        "switch the style to",
        "change style to",
        "άλλαξε το στυλ σε",
        "κάνε το στυλ",
    ];
    if let Some(style) = first(text, &to_style) {
        const STYLES: [(&[&str], &str); 4] = [
            (&["mac", "the mac one"], "mac"),
            (&["classic", "windows", "the classic one", "κλασικό"], "classic"),
            (&["cosmic"], "cosmic"),
            (&["iliada", "ιλιάδα"], "iliada"),
        ];
        return STYLES.iter().find(|(said, _)| is(style, said)).map(|(_, id)| ["style", *id]);
    }
    let icons = [
        "make my icons",
        "make the icons",
        "make all my icons",
        "make all icons",
        "make icons",
        "change my icons to",
        "change the icons to",
        "set my icons to",
        "set the icons to",
        "turn my icons",
        "κάνε τα εικονίδιά μου",
        "κάνε τα εικονίδια",
        "κάνε όλα τα εικονίδια",
        "άλλαξε τα εικονίδια σε",
    ];
    if let Some(look) = first(text, &icons) {
        const LOOKS: [(&[&str], &str); 4] = [
            (&["dark", "black", "σκούρα", "μαύρα"], "dark"),
            (&["colourful", "colorful", "in colour", "in color", "normal", "έγχρωμα", "κανονικά"], "colour"),
            (&["graphite", "grey", "gray", "γκρι", "γραφίτη", "γραφίτης"], "graphite"),
            (&["the accent colour", "the accent color", "στο χρώμα έμφασης"], "accent"),
        ];
        if let Some((_, how)) = LOOKS.iter().find(|(said, _)| is(look, said)) {
            return Some(["icons", *how]);
        }
        let colours = COLOURS.iter().filter(|(_, _, c)| !["grey", "default"].contains(c));
        // In Greek icons are neuter plural: "μπλε", "πράσινα", "κόκκινα".
        let plural = |el: &str| el.strip_suffix('ο').map(|stem| format!("{stem}α")).unwrap_or_else(|| el.to_owned());
        return colours
            .into_iter()
            .find(|(en, el, _)| is(look, &[*en, *el, &plural(el)]))
            .map(|(_, _, c)| ["icons", *c]);
    }
    let accent = [
        "make the accent colour",
        "make the accent color",
        "change the accent colour to",
        "change the accent color to",
        "set the accent colour to",
        "set the accent color to",
        "accent colour",
        "accent color",
        "κάνε το χρώμα έμφασης",
        "χρώμα έμφασης",
    ];
    let colour = first(text, &accent)?;
    COLOURS.iter().find(|(en, el, _)| is(colour, &[*en, *el])).map(|(_, _, c)| ["accent", *c])
}

/// `text`: without politeness and question mark.
pub fn parse(text: &str) -> Option<Quick> {
    let quick = |tool, input| Some(Quick { tool, input });
    if is(text, &TIME) {
        return quick(CLOCK, json!({}));
    }
    if let Some(there) = crate::world::asked(text) {
        return quick(CLOCK, there);
    }
    if let Some((what, when)) = reminder(text).or_else(|| timer(text)).or_else(|| alarm(text)) {
        return quick(REMIND, json!({ "what": what, "when": when }));
    }
    if let Some(said) = alarm_words(text).and_then(|(_, rest)| everyday::no_such_hour(rest)) {
        return quick(EVERYDAY, json!({ "what": "hour", "said": said }));
    }
    if let Some(input) = everyday::parse(text) {
        return quick(EVERYDAY, input);
    }
    if let Some((what, when)) = event(text) {
        return quick(ADD, json!({ "what": what, "when": when }));
    }
    if let Some(day) = calendar(text) {
        return quick(CALENDAR, json!({ "day": day }));
    }
    if is(text, &WHAT_PLAYS) {
        return quick(PLAYING, json!({}));
    }
    if let Some([what, how]) = setting(text) {
        return quick(SETTING, json!({ "what": what, "how": how }));
    }
    if let Some(what) = to_play(text) {
        return quick(PLAY, json!({ "what": what }));
    }
    if let Some(what) = about::parse(text) {
        return quick(COMPUTER, json!({ "what": what }));
    }
    if is(text, &SPACE_LEFT) {
        return quick(SPACE, json!({}));
    }
    if is(text, &BATTERY_LEFT) {
        return quick(BATTERY, json!({}));
    }
    let timer = first(text, &["stop", "cancel", "end", "turn off", "σταμάτα", "σταμάτησε", "ακύρωσε"]);
    if timer.is_some_and(|t| is(t, &["the timer", "timer", "my timer", "το χρονόμετρο", "χρονόμετρο"]))
    {
        return quick(STOP_TIMER, json!({}));
    }
    let alarms = ["the alarm", "alarm", "my alarm", "το ξυπνητήρι", "ξυπνητήρι"];
    if timer.is_some_and(|t| is(t, &alarms)) {
        return quick(STOP_TIMER, json!({ "alarm": true }));
    }
    if timer.is_some_and(|t| is(t, &["all alarms", "all my alarms", "all the alarms", "όλα τα ξυπνητήρια"]))
    {
        return quick(STOP_TIMER, json!({ "alarm": true, "all": true }));
    }
    if timer.is_some_and(|t| is(t, &["all timers", "all my timers", "all the timers", "όλα τα χρονόμετρα"]))
    {
        return quick(STOP_TIMER, json!({ "all": true }));
    }
    if is(text, &WHICH_ALARMS) {
        return quick(RINGING, json!({ "alarm": true }));
    }
    if is(text, &WHICH_TIMERS) {
        return quick(RINGING, json!({}));
    }
    if let Some(sum) = to_work_out(text) {
        return quick(SUM, json!({ "sum": sum }));
    }
    if let Some(what) = to_find(text) {
        return quick(FIND, json!({ "what": what }));
    }
    let (who, what) = contact(text)?;
    quick(CONTACT, json!({ "who": who, "what": what }))
}

/// Looks. JSON, like the tools.
pub async fn run(tool: &str, input: &Value) -> Result<String> {
    let of = |key: &str| input[key].as_str().unwrap_or_default().to_owned();
    match tool {
        CLOCK if !input["zone"].is_null() => Ok(crate::world::look(&of("zone")).to_string()),
        CLOCK => Ok(json!(iliada_bundle::day_and_time()).to_string()),
        CALENDAR => ask("org.iliada.Calendar", &["calendar", "json", &of("day")]).await,
        REMIND => ask("org.iliada.Calendar", &["calendar", "json-remind", "--", &of("what"), &of("when")]).await,
        ADD => ask("org.iliada.Calendar", &["calendar", "json-add", "--", &of("what"), &of("when")]).await,
        SETTING => {
            let done = ask("com.system76.CosmicSettings", &["settings", &of("what"), &of("how")]).await?;
            Ok(json!(done).to_string())
        }
        PLAYING => Ok(crate::desktop::media_now().await.unwrap_or_default().to_string()),
        PLAY => Ok(json!(ask("com.system76.CosmicPlayer", &["library", "play", "--", &of("what")]).await?).to_string()),
        SPACE => {
            let home = std::path::PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
            Ok(tokio::task::spawn_blocking(move || crate::space::left(&home)).await??.to_string())
        }
        STOP_TIMER => {
            let which = if input["alarm"] == true { "json-stop-alarm" } else { "json-stop-timer" };
            if input["all"] != true {
                return ask("org.iliada.Calendar", &["calendar", which]).await;
            }
            let mut all = Vec::new();
            loop {
                let stopped: Value = serde_json::from_str(&ask("org.iliada.Calendar", &["calendar", which]).await?)?;
                if stopped.is_null() {
                    return Ok(json!(all).to_string());
                }
                all.push(stopped);
            }
        }
        RINGING => ask("org.iliada.Calendar", &["calendar", "json-ringing"]).await,
        SUM => {
            let hits = crate::tools::search_hits(&of("sum")).await?;
            let answer = hits.as_array().into_iter().flatten().find(|h| h["kind"] == "Answer");
            let answer = answer
                .and_then(|h| h["title"].as_str())
                .context(either("that is not something to work out", "αυτό δεν είναι κάτι που υπολογίζεται"))?;
            Ok(json!(answer.trim_start_matches("= ")).to_string())
        }
        COMPUTER => Ok(about::look(&of("what")).await?.to_string()),
        EVERYDAY => Ok(everyday::look(input).to_string()),
        BATTERY => Ok(crate::desktop::battery().await.unwrap_or_default().to_string()),
        FIND => {
            let what = of("what");
            let said = ask("com.system76.CosmicFiles", &["files", "find", "--", &what]).await?;
            let found = files(&said);
            ensure!(
                !found.is_empty(),
                say!(
                    "no file or folder on this computer has {what} in its name",
                    "κανένα αρχείο ή φάκελος δεν έχει το {what} στο όνομά του"
                )
            );
            Ok(json!(found).to_string())
        }
        CONTACT => {
            let (who, what) = (of("who"), of("what"));
            let found: Value = serde_json::from_str(&ask("org.iliada.Contacts", &["contacts", "json", &who]).await?)?;
            let known = known(&found, &what);
            // Nothing about this one: the model may know where else to look.
            ensure!(
                !known.is_empty(),
                say!(
                    "the contacts on this computer have no {what} for {who}",
                    "οι επαφές σε αυτόν τον υπολογιστή δεν έχουν {what} για: {who}"
                )
            );
            Ok(Value::from(known).to_string())
        }
        _ => bail!("{tool} looks at nothing"),
    }
}

async fn ask(app: &str, args: &[&str]) -> Result<String> {
    let name = match args[0] {
        "contacts" => "Contacts",
        "files" => "Files",
        "library" => "Media Player",
        "settings" => "Settings",
        _ => "Calendar",
    };
    crate::intents::may_use(app, name)?;
    let out = tokio::process::Command::new("iliada-control").args(args).stdin(std::process::Stdio::null()).output();
    // Without the cause: "deadline has elapsed" helps nobody.
    let out = tokio::time::timeout(std::time::Duration::from_secs(20), out).await.map_err(|_| {
        let name = iliada_types::lang::app_name(name);
        anyhow::anyhow!(iliada_types::say!("{name} took too long to answer", "δεν ήρθε απάντηση εγκαίρως: {name}"))
    })??;
    ensure!(out.status.success(), "{}", crate::intents::said(&String::from_utf8_lossy(&out.stderr)));
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// What `iliada-control files find` found, without what it says about it.
fn files(said: &str) -> Vec<&str> {
    said.lines().filter(|l| l.starts_with("~/")).collect()
}

/// The newest few: more than that is a list nobody reads.
fn found(el: bool, all: &[Value]) -> String {
    const SHOWN: usize = 8;
    let names: Vec<&str> = all.iter().filter_map(Value::as_str).take(SHOWN).collect();
    let more = all.len().saturating_sub(SHOWN);
    let list = names.join("\n- ");
    match (all.len(), more, el) {
        (1, _, false) => format!("Here it is: {list}"),
        (1, _, true) => format!("Το βρήκα: {list}"),
        (_, 0, false) => format!("I found these, the newest first:\n- {list}"),
        (_, 0, true) => format!("Βρήκα αυτά, τα πιο πρόσφατα πρώτα:\n- {list}"),
        (_, _, false) => format!("I found these, the newest first:\n- {list}\nand {more} more."),
        (_, _, true) => format!("Βρήκα αυτά, τα πιο πρόσφατα πρώτα:\n- {list}\nκαι άλλα {more}."),
    }
}

fn space(el: bool, left: &Value) -> String {
    let gb = |k: &str| left[k].as_f64().unwrap_or_default();
    let (free, total) = (gb("free_gb"), gb("total_gb"));
    // Tenths only matter when there is little.
    let free = if free < 10.0 { format!("{free:.1}") } else { format!("{free:.0}") };
    if el {
        format!("Μένουν {} GB ελεύθερα από {total:.0} GB.", free.replace('.', ","))
    } else {
        format!("{free} GB of {total:.0} GB are free.")
    }
}

fn battery(el: bool, now: &Value) -> String {
    let charging = now["charging"] == true;
    match (now["percent"].as_u64(), el) {
        (None, false) => "This computer has no battery.".into(),
        (None, true) => "Αυτός ο υπολογιστής δεν έχει μπαταρία.".into(),
        (Some(100), false) if charging => "The battery is full.".into(),
        (Some(100), true) if charging => "Η μπαταρία είναι γεμάτη.".into(),
        (Some(p), false) => format!("The battery is at {p}%{}.", if charging { " and charging" } else { "" }),
        (Some(p), true) => format!("Η μπαταρία είναι στο {p}%{}.", if charging { " και φορτίζει" } else { "" }),
    }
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

pub(crate) const WEEKDAYS: [(&str, &str); 7] = [
    ("Monday", "Δευτέρα"),
    ("Tuesday", "Τρίτη"),
    ("Wednesday", "Τετάρτη"),
    ("Thursday", "Πέμπτη"),
    ("Friday", "Παρασκευή"),
    ("Saturday", "Σάββατο"),
    ("Sunday", "Κυριακή"),
];

pub(crate) const MONTHS: [(&str, &str); 12] = [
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

/// "Monday 2026-12-28 14:05": the time, and "Monday 28 December".
fn in_words(hours: Hours, now: &str) -> Option<(String, String)> {
    let mut words = now.split(' ');
    let (weekday, date, time) = (words.next()?, words.next()?, words.next()?);
    let mut date = date.split('-').skip(1).map(|n| n.parse::<usize>().ok());
    let month = MONTHS.get(date.next()??.checked_sub(1)?)?;
    let day = date.next()??;
    let greek = WEEKDAYS.iter().find(|(en, _)| *en == weekday)?.1;
    let date = if hours.el { format!("{greek} {day} {}", month.1) } else { format!("{weekday} {day} {}", month.0) };
    Some((hours.write(time), date))
}

fn clock(hours: Hours, now: &str) -> Option<String> {
    let (time, date) = in_words(hours, now)?;
    Some(if hours.el { format!("Είναι {time}, {date}.") } else { format!("It is {time} on {date}.") })
}

/// "Timer: the eggs" → "the eggs", "Timer" → "".
fn timer_for(title: &str) -> Option<&str> {
    let rest = ["Timer", "Χρονόμετρο"].iter().find_map(|t| title.strip_prefix(t))?;
    if rest.is_empty() { Some(rest) } else { rest.strip_prefix(": ") }
}

fn is_alarm(title: &str) -> bool {
    ["Alarm", "Ξυπνητήρι"].contains(&title)
}

fn alarm_stopped(hours: Hours, stopped: &Value) -> String {
    if !stopped.is_null() && !is_alarm(stopped["title"].as_str().unwrap_or_default()) {
        // A timer was ringing.
        return timer_stopped(hours, stopped);
    }
    let hour = hours.write(stopped["at"].as_str().unwrap_or_default().rsplit(' ').next().unwrap_or_default());
    match (stopped.is_null(), hours.el) {
        (true, false) => "No alarm is set.".into(),
        (true, true) => "Δεν υπάρχει ξυπνητήρι.".into(),
        (_, false) => format!("The alarm for {hour} is off."),
        (_, true) => format!("Το ξυπνητήρι για τις {hour} έκλεισε."),
    }
}

fn timer_stopped(hours: Hours, stopped: &Value) -> String {
    if is_alarm(stopped["title"].as_str().unwrap_or_default()) {
        return alarm_stopped(hours, stopped);
    }
    let of = |k: &str| stopped[k].as_str().unwrap_or_default();
    let what = timer_for(of("title")).filter(|w| !w.is_empty()).map(|w| format!(" ({w})")).unwrap_or_default();
    let hour = hours.write(of("at").rsplit(' ').next().unwrap_or_default());
    match (stopped.is_null(), hours.el) {
        (true, false) => "No timer is set.".into(),
        (true, true) => "Δεν υπάρχει χρονόμετρο.".into(),
        (_, false) => format!("The timer for {hour}{what} is stopped."),
        (_, true) => format!("Το χρονόμετρο για τις {hour}{what} σταμάτησε."),
    }
}

fn all_stopped(hours: Hours, alarms: bool, stopped: &[Value]) -> String {
    let one = |v: &Value| if alarms { alarm_stopped(hours, v) } else { timer_stopped(hours, v) };
    match (stopped, alarms, hours.el) {
        ([], ..) => one(&Value::Null),
        ([only], ..) => one(only),
        (all, true, false) => format!("The {} alarms are off.", all.len()),
        (all, true, true) => format!("Έκλεισαν και τα {} ξυπνητήρια.", all.len()),
        (all, false, false) => format!("The {} timers are stopped.", all.len()),
        (all, false, true) => format!("Σταμάτησαν και τα {} χρονόμετρα.", all.len()),
    }
}

/// The alarms with when they ring, or the timers with how long that is.
fn will_ring(hours: Hours, alarms: bool, all: &[Value]) -> String {
    let title = |v: &Value| v["title"].as_str().unwrap_or_default().to_owned();
    let of_these = all.iter().filter(|v| is_alarm(&title(v)) == alarms);
    let said = of_these.map(|v| match timer_for(&title(v)) {
        Some(what) => {
            let what = if what.is_empty() { String::new() } else { format!(" ({what})") };
            let left = how_long(hours.el, v["left"].as_u64().unwrap_or_default());
            if hours.el {
                format!("Το χρονόμετρο{what} θα χτυπήσει σε {left}.")
            } else {
                format!("The timer{what} rings in {left}.")
            }
        }
        None => will_remind(hours, &title(v), v["at"].as_str().unwrap_or_default()),
    });
    let said = said.collect::<Vec<_>>().join("\n");
    match (said.is_empty(), alarms) {
        (false, _) => said,
        (_, true) => alarm_stopped(hours, &Value::Null),
        (_, false) => timer_stopped(hours, &Value::Null),
    }
}

/// "1 hour and 5 minutes", "4 minutes and 10 seconds": two units at most.
fn how_long(el: bool, seconds: u64) -> String {
    let units = [
        (seconds / 3600, ["hour", "hours", "ώρα", "ώρες"]),
        (seconds / 60 % 60, ["minute", "minutes", "λεπτό", "λεπτά"]),
        (seconds % 60, ["second", "seconds", "δευτερόλεπτο", "δευτερόλεπτα"]),
    ];
    let start = units.iter().position(|(n, _)| *n > 0).unwrap_or(2);
    let said = units.iter().skip(start).take(2).enumerate().filter(|(i, (n, _))| *i == 0 || *n > 0);
    let said = said.map(|(_, (n, names))| format!("{n} {}", names[usize::from(el) * 2 + usize::from(*n != 1)]));
    said.collect::<Vec<_>>().join(if el { " και " } else { " and " })
}

/// For a timer of some seconds the hour and minute say nothing.
fn soon(el: bool, title: &str, when: &str) -> Option<String> {
    let n: u64 = when.strip_prefix("in ")?.strip_suffix(" seconds")?.parse().ok()?;
    let what = timer_for(title)?;
    let what = if what.is_empty() { String::new() } else { format!(" ({what})") };
    let long = how_long(el, n);
    Some(if el {
        format!("Το χρονόμετρο{what} θα χτυπήσει σε {long}.")
    } else {
        format!("The timer{what} rings in {long}.")
    })
}

fn will_remind(hours: Hours, title: &str, at: &str) -> String {
    let el = hours.el;
    if let (Some(what), Some((time, _))) = (timer_for(title), in_words(hours, at)) {
        let what = if what.is_empty() { String::new() } else { format!(" ({what})") };
        return if el {
            format!("Το χρονόμετρο{what} θα χτυπήσει στις {time}.")
        } else {
            format!("The timer{what} rings at {time}.")
        };
    }
    match in_words(hours, at) {
        Some((time, date)) if is_alarm(title) && el => format!("Το ξυπνητήρι θα χτυπήσει στις {time}, {date}."),
        Some((time, date)) if is_alarm(title) => format!("The alarm rings at {time} on {date}."),
        Some((time, date)) if el => format!("Θα σας το θυμίσω στις {time}, {date}: {title}."),
        Some((time, date)) => format!("I will remind you at {time} on {date}: {title}."),
        None => title.to_owned(),
    }
}

fn added(hours: Hours, event: &Value) -> String {
    let title = event["title"].as_str().unwrap_or_default();
    let Some((time, date)) = in_words(hours, event["at"].as_str().unwrap_or_default()) else { return title.into() };
    match (event["whole_day"] == true, hours.el) {
        (true, false) => format!("{title} is in your calendar for {date}."),
        (true, true) => format!("Στο ημερολόγιό σας, {date}: {title}."),
        (false, false) => format!("{title} is in your calendar for {date} at {time}."),
        (false, true) => format!("Στο ημερολόγιό σας, {date} στις {time}: {title}."),
    }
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

fn agenda(hours: Hours, day: &str, events: &[Value]) -> String {
    let el = hours.el;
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
        let hour = |k: &str| e[k].as_str().map(|h| hours.write(h));
        let when = match (hour("from"), hour("to")) {
            (Some(from), Some(to)) if from != to => format!("{from}-{to}"),
            (Some(from), Some(_)) => from,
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

/// "Playing ~/Music/ABBA/Waterloo.mp3" → "Playing Waterloo."
fn plays(el: bool, said: &str) -> String {
    let name = std::path::Path::new(said).file_stem().unwrap_or_default().to_string_lossy();
    // "02 Waterloo", "2. Waterloo", "02 - Waterloo", but "99 Luftballons".
    let rest = name.trim_start_matches(|c: char| c.is_ascii_digit());
    let number = &name[..name.len() - rest.len()];
    let title = rest.trim_start_matches([' ', '.', '-', '_']);
    let marked = number.starts_with('0') || rest.starts_with(['.', '-']) || rest.starts_with(" -");
    let track = (1..=3).contains(&number.len()) && marked && title.starts_with(char::is_alphabetic);
    let name = if track { title } else { &name };
    if el { format!("Παίζει: {name}.") } else { format!("Playing {name}.") }
}

fn playing(el: bool, now: &Value) -> String {
    let text = |k: &str| now[k].as_str().unwrap_or_default();
    if text("title").is_empty() {
        return if el { "Δεν παίζει κάτι." } else { "Nothing is playing." }.into();
    }
    let by = if text("by").is_empty() { String::new() } else { format!(" - {}", text("by")) };
    let paused = match (text("state") == "playing", el) {
        (true, _) => "",
        (false, false) => " (paused)",
        (false, true) => " (σε παύση)",
    };
    format!("{}{by}{paused}", text("title"))
}

/// The answer in words; `el`: in Greek.
pub fn answer(el: bool, q: &Quick, result: &Value) -> String {
    let list = result.as_array().map(Vec::as_slice).unwrap_or_default();
    match q.tool {
        CLOCK if !q.input["zone"].is_null() => {
            crate::world::answer(Hours::chosen(el), q.input["place"].as_str().unwrap_or_default(), result)
        }
        CLOCK => {
            let now = result.as_str().unwrap_or_default();
            clock(Hours::chosen(el), now).unwrap_or_else(|| now.to_owned())
        }
        REMIND => {
            let text = |k: &str| result[k].as_str().unwrap_or_default();
            let when = q.input["when"].as_str().unwrap_or_default();
            soon(el, text("title"), when).unwrap_or_else(|| will_remind(Hours::chosen(el), text("title"), text("at")))
        }
        ADD => added(Hours::chosen(el), result),
        PLAY => plays(el, result.as_str().unwrap_or_default()),
        PLAYING => playing(el, result),
        SETTING if el => "Έγινε.".into(),
        SETTING => result.as_str().unwrap_or_default().into(),
        SPACE => space(el, result),
        BATTERY => battery(el, result),
        EVERYDAY => everyday::answer(el, &q.input, result),
        COMPUTER => about::answer(el, q.input["what"].as_str().unwrap_or_default(), result),
        RINGING => will_ring(Hours::chosen(el), q.input["alarm"] == true, list),
        STOP_TIMER if q.input["all"] == true => all_stopped(Hours::chosen(el), q.input["alarm"] == true, list),
        STOP_TIMER if q.input["alarm"] == true => alarm_stopped(Hours::chosen(el), result),
        STOP_TIMER => timer_stopped(Hours::chosen(el), result),
        SUM if el => format!("Κάνει {}.", result.as_str().unwrap_or_default()),
        SUM => format!("That is {}.", result.as_str().unwrap_or_default()),
        FIND => found(el, list),
        CALENDAR => agenda(Hours::chosen(el), q.input["day"].as_str().unwrap_or_default(), list),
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

    const EN: Hours = Hours { hours_24: true, el: false };
    const EL: Hours = Hours { hours_24: true, el: true };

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
            ("show me my calendar", "today"),
            ("what's my schedule for tomorrow?", "tomorrow"),
            ("show my calendar for monday", "monday"),
            ("τι έχω αύριο;", "tomorrow"),
            ("Τι έχω να κάνω την Τρίτη", "tuesday"),
            ("τι έχω στο ημερολόγιο το Σάββατο;", "saturday"),
        ] {
            assert_eq!(asked(said), Some((CALENDAR, json!({ "day": day }))), "{said}");
        }
    }

    #[test]
    fn reminders_are_understood() {
        for (said, what, when) in [
            ("remind me in 20 minutes to check the oven", "Check the oven", "in 20 minutes"),
            ("Homer, remind me to call mum at 17:00", "Call mum", "17:00"),
            ("remind me to call mum at 5 pm please", "Call mum", "17:00"),
            ("remind me tomorrow at 9:30 to pay the rent", "Pay the rent", "tomorrow 09:30"),
            ("remind me to pay the rent on friday", "Pay the rent", "friday"),
            ("remind me in an hour about the laundry", "The laundry", "in 1 hours"),
            ("remind me to be at the bank at 12 am", "Be at the bank", "00:00"),
            ("remind me to call mum tomorrow at 9", "Call mum", "tomorrow 09:00"),
            ("remind me on friday at 2 to see the dentist", "See the dentist", "friday 14:00"),
            ("remind me to call mum tomorrow at 7 in the evening", "Call mum", "tomorrow 19:00"),
            ("θύμισέ μου να πάρω ψωμί αύριο στις 9 το πρωι", "Πάρω ψωμί", "tomorrow 09:00"),
            ("θύμισέ μου σε 10 λεπτά να κλείσω το φούρνο", "Κλείσω το φούρνο", "in 10 minutes"),
            ("θύμισέ μου να πάρω τη Μαρία αύριο στις 18:00", "Πάρω τη Μαρία", "tomorrow 18:00"),
        ] {
            assert_eq!(asked(said), Some((REMIND, json!({ "what": what, "when": when }))), "{said}");
        }
        assert_eq!(
            will_remind(EN, "Call mum", "Monday 2026-12-28 17:00"),
            "I will remind you at 17:00 on Monday 28 December: Call mum."
        );
        assert_eq!(
            will_remind(EL, "Γάλα", "Monday 2026-12-28 17:00"),
            "Θα σας το θυμίσω στις 17:00, Δευτέρα 28 Δεκεμβρίου: Γάλα."
        );
    }

    #[test]
    fn alarms_are_understood() {
        for (said, what, when) in [
            ("wake me up at 7", "Alarm", "07:00"),
            ("Homer, wake me at 6:30 please", "Alarm", "06:30"),
            ("wake me up tomorrow at 5", "Alarm", "tomorrow 05:00"),
            ("wake me up at 7 tomorrow", "Alarm", "tomorrow 07:00"),
            ("wake me up tomorrow morning at 7:15", "Alarm", "tomorrow 07:15"),
            ("wake me up in 20 minutes", "Alarm", "in 20 minutes"),
            ("set an alarm for 7", "Alarm", "07:00"),
            ("set an alarm for 6 pm", "Alarm", "18:00"),
            ("set an alarm for 7 in the evening", "Alarm", "19:00"),
            ("set an alarm for friday at 8", "Alarm", "friday 08:00"),
            ("ξύπνησέ με στις 7", "Ξυπνητήρι", "07:00"),
            ("βάλε ξυπνητήρι για τις 7:30", "Ξυπνητήρι", "07:30"),
            ("βάλε ξυπνητήρι αύριο στις 7", "Ξυπνητήρι", "tomorrow 07:00"),
        ] {
            assert_eq!(asked(said), Some((REMIND, json!({ "what": what, "when": when }))), "{said}");
        }
        for said in
            ["wake me up", "wake me up tomorrow", "set an alarm", "wake me up at 12", "wake me up at 7 every day"]
        {
            assert_eq!(asked(said), None, "{said}");
        }
        for said in ["stop the alarm", "turn off my alarm", "σταμάτα το ξυπνητήρι"] {
            assert_eq!(asked(said), Some((STOP_TIMER, json!({ "alarm": true }))), "{said}");
        }
        let at = "Monday 2026-12-28 07:00";
        assert_eq!(will_remind(EN, "Alarm", at), "The alarm rings at 07:00 on Monday 28 December.");
        assert_eq!(will_remind(EL, "Ξυπνητήρι", at), "Το ξυπνητήρι θα χτυπήσει στις 07:00, Δευτέρα 28 Δεκεμβρίου.");
        let set = json!({ "title": "Alarm", "at": at });
        assert_eq!(alarm_stopped(EN, &set), "The alarm for 07:00 is off.");
        assert_eq!(timer_stopped(EN, &set), "The alarm for 07:00 is off.", "it was ringing");
        assert_eq!(alarm_stopped(EL, &Value::Null), "Δεν υπάρχει ξυπνητήρι.");
        let timer = json!({ "title": "Timer", "at": at });
        assert_eq!(alarm_stopped(EN, &timer), "The timer for 07:00 is stopped.");
    }

    #[test]
    fn what_will_ring_is_said_and_all_of_it_can_be_stopped() {
        for said in ["What alarms do I have?", "do I have an alarm", "τι ξυπνητηρια εχω"] {
            assert_eq!(asked(said), Some((RINGING, json!({ "alarm": true }))), "{said}");
        }
        for said in ["what timers are set?", "how long is left on the timer?", "πόση ώρα μένει;"] {
            assert_eq!(asked(said), Some((RINGING, json!({}))), "{said}");
        }
        assert_eq!(asked("cancel all my alarms"), Some((STOP_TIMER, json!({ "alarm": true, "all": true }))));
        assert_eq!(asked("stop all timers"), Some((STOP_TIMER, json!({ "all": true }))));
        for (said, when) in [("set an alarm for noon", "12:00"), ("wake me up at midnight", "00:00")] {
            assert_eq!(asked(said), Some((REMIND, json!({ "what": "Alarm", "when": when }))), "{said}");
        }
        let at = "Monday 2026-12-28 07:00";
        let all = [
            json!({ "title": "Timer: the eggs", "at": at, "left": 250 }),
            json!({ "title": "Alarm", "at": at, "left": 9000 }),
            json!({ "title": "Χρονόμετρο", "at": at, "left": 3601 }),
        ];
        assert_eq!(will_ring(EN, true, &all), "The alarm rings at 07:00 on Monday 28 December.");
        assert_eq!(
            will_ring(EN, false, &all),
            "The timer (the eggs) rings in 4 minutes and 10 seconds.\nThe timer rings in 1 hour."
        );
        assert_eq!(will_ring(EN, true, &all[..1]), "No alarm is set.");
        assert_eq!(will_ring(EL, false, &[]), "Δεν υπάρχει χρονόμετρο.");
        assert_eq!(how_long(true, 61), "1 λεπτό και 1 δευτερόλεπτο");
        assert_eq!(all_stopped(EN, true, &[]), "No alarm is set.");
        assert_eq!(all_stopped(EN, true, &all[1..2]), "The alarm for 07:00 is off.");
        assert_eq!(all_stopped(EN, false, &all[..2]), "The 2 timers are stopped.");
    }

    #[test]
    fn a_timer_is_a_reminder_that_far_ahead() {
        for (said, what, when) in [
            ("set a timer for 10 minutes", "Timer", "in 10 minutes"),
            ("Homer, set a timer for an hour please", "Timer", "in 1 hours"),
            ("timer 5 min", "Timer", "in 5 minutes"),
            ("start a 10 minute timer", "Timer", "in 10 minutes"),
            ("set a 10-minute timer for the eggs", "Timer: the eggs", "in 10 minutes"),
            ("set a timer for 3 minutes for the tea", "Timer: the tea", "in 3 minutes"),
            ("βάλε χρονόμετρο για 10 λεπτά", "Χρονόμετρο", "in 10 minutes"),
            ("set a timer for 40 seconds", "Timer", "in 40 seconds"),
            ("90 second timer", "Timer", "in 90 seconds"),
            ("set a timer for half an hour", "Timer", "in 30 minutes"),
            ("set a timer for an hour and a half for the bread", "Timer: the bread", "in 90 minutes"),
            ("set a timer for 1 hour and 30 minutes", "Timer", "in 90 minutes"),
            ("set a 1 hour 5 minute timer", "Timer", "in 65 minutes"),
            ("βάλε χρονόμετρο για 45 δευτερόλεπτα", "Χρονόμετρο", "in 45 seconds"),
            ("βάλε χρονόμετρο για μισή ώρα", "Χρονόμετρο", "in 30 minutes"),
            ("βάλε χρονόμετρο για μία ώρα και μισή", "Χρονόμετρο", "in 90 minutes"),
        ] {
            assert_eq!(asked(said), Some((REMIND, json!({ "what": what, "when": when }))), "{said}");
        }
        for said in [
            "set a timer",
            "timer",
            "set a timer for 0 minutes",
            "set a timer for 5 moons",
            "set a timer for 5 minutes and",
            "set a timer for 5 minutes 2 hours",
            "set a timer for 2 days",
        ] {
            assert!(asked(said).is_none(), "{said}");
        }
        for said in ["stop the timer", "Cancel my timer", "σταμάτα το χρονομετρο"] {
            assert_eq!(asked(said), Some((STOP_TIMER, json!({}))), "{said}");
        }
        let at = "Monday 2026-12-28 17:00";
        assert_eq!(will_remind(EN, "Timer", at), "The timer rings at 17:00.");
        assert_eq!(will_remind(EN, "Timer: the eggs", at), "The timer (the eggs) rings at 17:00.");
        assert_eq!(
            soon(false, "Timer: the eggs", "in 40 seconds").unwrap(),
            "The timer (the eggs) rings in 40 seconds."
        );
        assert_eq!(soon(true, "Χρονόμετρο", "in 40 seconds").unwrap(), "Το χρονόμετρο θα χτυπήσει σε 40 δευτερόλεπτα.");
        assert!(soon(false, "Timer", "in 2 minutes").is_none() && soon(false, "Bread", "in 40 seconds").is_none());
        assert_eq!(will_remind(EL, "Χρονόμετρο", at), "Το χρονόμετρο θα χτυπήσει στις 17:00.");
        assert_eq!(timer_stopped(EN, &Value::Null), "No timer is set.");
        assert_eq!(timer_stopped(EL, &Value::Null), "Δεν υπάρχει χρονόμετρο.");
        let eggs = json!({ "title": "Timer: the eggs", "at": at });
        assert_eq!(timer_stopped(EN, &eggs), "The timer for 17:00 (the eggs) is stopped.");
    }

    #[test]
    fn music_and_videos_are_understood() {
        for (said, what) in [
            ("play Waterloo by ABBA", "Waterloo by ABBA"),
            ("Homer, please play the movie Heart of Stone", "the movie Heart of Stone"),
            ("παίξε μου Χατζιδάκι", "Χατζιδάκι"),
        ] {
            assert_eq!(asked(said), Some((PLAY, json!({ "what": what }))), "{said}");
        }
        for said in [
            "play",
            "play music",
            "play some music",
            "play something by Bach",
            "play a game",
            "play it",
            "play Waterloo and send it to Bob",
        ] {
            assert_ne!(asked(said).map(|q| q.0), Some(PLAY), "{said}");
        }
        assert_eq!(asked("what song is this?"), Some((PLAYING, json!({}))));
        assert_eq!(asked("τι παίζει;"), Some((PLAYING, json!({}))));
        assert_eq!(plays(false, "Playing ~/Music/ABBA/Waterloo.mp3"), "Playing Waterloo.");
        assert_eq!(plays(true, "Playing ~/Music/ABBA/02 Waterloo.mp3"), "Παίζει: Waterloo.");
        assert_eq!(plays(false, "Playing ~/Music/2. Waterloo.mp3"), "Playing Waterloo.");
        assert_eq!(plays(false, "Playing ~/Music/99 Luftballons.mp3"), "Playing 99 Luftballons.");
        assert_eq!(plays(false, "Playing ~/Music/1979.mp3"), "Playing 1979.");
        assert_eq!(playing(false, &Value::Null), "Nothing is playing.");
        let now = json!({ "state": "paused", "title": "Waterloo", "by": "ABBA" });
        assert_eq!(playing(false, &now), "Waterloo - ABBA (paused)");
    }

    #[test]
    fn settings_are_understood() {
        for (said, what, how) in [
            ("hide the dock", "dock", "hide"),
            ("Homer, please make the dock bigger", "dock", "bigger"),
            ("use the 24 hour clock", "clock", "24"),
            ("switch to the Mac style", "style", "mac"),
            ("make it look like Windows", "style", "classic"),
            ("change the accent color to gray", "accent", "grey"),
            ("set the accent colour to default", "accent", "default"),
            ("change the style to classic", "style", "classic"),
            ("άλλαξε το στυλ σε Mac", "style", "mac"),
            ("κάνε το χρώμα έμφασης πράσινο", "accent", "green"),
            ("make my icons graphite", "icons", "graphite"),
            ("make the icons orange", "icons", "orange"),
            ("change my icons to blue", "icons", "blue"),
            ("make my icons dark", "icons", "dark"),
            ("make the icons colourful", "icons", "colour"),
            ("κάνε τα εικονίδια πράσινα", "icons", "green"),
            ("κάνε τα εικονίδια πορτοκαλί", "icons", "orange"),
            ("κάνε τα εικονίδια σκούρα", "icons", "dark"),
            ("κρύψε το dock", "dock", "hide"),
            ("δείξε το dock", "dock", "show"),
            ("κρύψε τη μπάρα εφαρμογών", "dock", "hide"),
            ("κάνε την μπάρα εφαρμογών μεγαλύτερη", "dock", "bigger"),
        ] {
            assert_eq!(asked(said), Some((SETTING, json!({ "what": what, "how": how }))), "{said}");
        }
        for said in [
            "hide the dock and open Files",
            "accent colour",
            "make the dock sing",
            "blue",
            "set the table",
            "make the icons bigger",
        ] {
            assert_ne!(asked(said).map(|q| q.0), Some(SETTING), "{said}");
        }
    }

    #[test]
    fn questions_about_people_are_understood() {
        for (said, who, what) in [
            ("what is Maria's number?", "Maria", "phone"),
            ("Maria Papa’s email address", "Maria Papa", "email"),
            ("what is the phone number of Μαρία?", "Μαρία", "phone"),
            ("give me the email of Maria Papa", "Maria Papa", "email"),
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
    fn questions_about_space_are_understood() {
        for said in ["How much disk space is left?", "how much space do I have left", "πόσος χώρος μένει;"]
        {
            assert_eq!(asked(said), Some((SPACE, json!({}))), "{said}");
        }
        for said in ["how much space is left in the garage?", "what takes the most space?"] {
            assert_eq!(asked(said), None, "{said}");
        }
        assert_eq!(space(false, &json!({ "free_gb": 113.4, "total_gb": 255.9 })), "113 GB of 256 GB are free.");
        assert_eq!(space(true, &json!({ "free_gb": 2.4, "total_gb": 64.0 })), "Μένουν 2,4 GB ελεύθερα από 64 GB.");
    }

    #[test]
    fn sums_are_understood() {
        for (said, sum) in [
            ("What is 15 percent of 80?", "15% of 80"),
            ("calculate 15 * 3", "15 * 3"),
            ("12 times 3", "12 * 3"),
            ("πόσο κάνει 12 επί 3;", "12 * 3"),
            ("(2+3)*4", "(2+3)*4"),
            ("convert 5 miles to km", "5 miles to km"),
            ("what's 100 usd in eur?", "100 usd in eur"),
        ] {
            assert_eq!(asked(said), Some((SUM, json!({ "sum": sum }))), "{said}");
        }
        for said in [
            "what is 42",
            "what is 5 in roman numerals",
            "210-1234567",
            "40%",
            "what is love",
            "3 ways to learn to cook rice",
        ] {
            assert_eq!(asked(said), None, "{said}");
        }
    }

    #[test]
    fn questions_about_the_battery_are_understood() {
        for said in ["How much battery is left?", "battery", "πόση μπαταρια μένει;"] {
            assert_eq!(asked(said), Some((BATTERY, json!({}))), "{said}");
        }
        assert_eq!(asked("how much battery does the new phone have?"), None);
        let at = |p: u64, charging: bool| json!({ "percent": p, "charging": charging });
        assert_eq!(battery(false, &at(81, false)), "The battery is at 81%.");
        assert_eq!(battery(true, &at(81, true)), "Η μπαταρία είναι στο 81% και φορτίζει.");
        assert_eq!(battery(false, &at(100, true)), "The battery is full.");
        assert_eq!(battery(false, &Value::Null), "This computer has no battery.");
    }

    #[test]
    fn files_to_find_are_understood() {
        for (said, what) in [
            ("find letter", "letter"),
            ("Homer, find my tax return please", "tax return"),
            ("find the file called budget", "budget"),
            ("find the budget file", "budget"),
            ("where is the file “plan b”?", "plan b"),
            ("βρες το τιμολόγιο", "τιμολόγιο"),
            ("πού είναι το αρχείο άδεια;", "άδεια"),
        ] {
            assert_eq!(asked(said), Some((FIND, json!({ "what": what }))), "{said}");
        }
        for said in [
            "find",
            "find it",
            "find a recipe",
            "find me a hotel",
            "find out who won",
            "find flights to Rome",
            "find the best phone",
            "find my letter and send it to Bob",
            "where is my phone?",
            "where is Athens?",
        ] {
            assert_eq!(asked(said), None, "{said}");
        }
        let said = "~/Documents/letter.odt\n~/Letters/\n(70 in all, the newest shown: add a word)";
        assert_eq!(files(said), ["~/Documents/letter.odt", "~/Letters/"]);
        assert!(files("Nothing has a name like that.").is_empty());
        assert_eq!(found(false, &[json!("~/a")]), "Here it is: ~/a");
        let many = vec![json!("~/a"); 10];
        assert!(found(false, &many).ends_with("- ~/a\nand 2 more."));
    }

    #[test]
    fn events_are_put_in_the_calendar() {
        for (said, what, when) in [
            ("add dentist tomorrow at 9", "Dentist", "tomorrow 09:00"),
            ("Add a meeting with Nikos on Friday at 14:30", "Meeting with Nikos", "friday 14:30"),
            ("add dentist to my calendar tomorrow at 9 am", "Dentist", "tomorrow 09:00"),
            ("put lunch with Maria in my calendar for Friday at 13:00", "Lunch with Maria", "friday 13:00"),
            ("add holiday on Monday to my calendar", "Holiday", "monday"),
            ("schedule yoga on Tuesday", "Yoga", "tuesday"),
            ("πρόσθεσε οδοντίατρος αύριο στις 9:00", "Οδοντίατρος", "tomorrow 09:00"),
            ("βάλε γιόγκα στο ημερολόγιο την Τρίτη στις 18:00", "Γιόγκα", "tuesday 18:00"),
        ] {
            assert_eq!(asked(said), Some((ADD, json!({ "what": what, "when": when }))), "{said}");
        }
        for said in [
            "add milk tomorrow",
            "add milk to my shopping list",
            "add it to my calendar tomorrow",
            "add dentist to my calendar",
            "add 5 and 7",
            "put the computer to sleep at 22:00",
            "add a reminder for tomorrow at 9:00",
            "add Maria to my contacts",
        ] {
            assert_ne!(asked(said).map(|a| a.0), Some(ADD), "{said}");
        }
        assert_eq!(asked("add an alarm for 7:30").unwrap().0, REMIND);
        let event = json!({ "title": "Dentist", "at": "Friday 2027-01-01 09:00", "whole_day": false });
        assert_eq!(added(EN, &event), "Dentist is in your calendar for Friday 1 January at 09:00.");
        assert_eq!(added(EL, &event), "Στο ημερολόγιό σας, Παρασκευή 1 Ιανουαρίου στις 09:00: Dentist.");
        let day = json!({ "title": "Holiday", "at": "Friday 2027-01-01 00:00", "whole_day": true });
        assert_eq!(added(EN, &day), "Holiday is in your calendar for Friday 1 January.");
    }

    #[test]
    fn steps_are_called_what_they_are() {
        let step = |said: &str| {
            let q = quick::parse(said).unwrap();
            describe(q.tool, &q.input)
        };
        assert_eq!(step("wake me up at 7"), Some("Set an alarm"));
        assert_eq!(step("set a timer for 10 minutes for the eggs"), Some("Set a timer"));
        assert_eq!(step("remind me at 17:00 to call mum"), Some("Set a reminder"));
        assert_eq!(step("help"), Some("Look what Homer can do"));
    }

    #[test]
    fn the_rest_is_left_to_the_model() {
        for said in [
            "what's on",
            "what's on TV tonight?",
            "what do I have to do to install Firefox?",
            "what is my number?",
            "what is the address of the museum?",
            "what is the number of the bus to town",
            "what is the number?",
            "what is the plural of phone",
            "what time is it in the meeting room?",
            "what is the meaning of the number",
            "what's today's number",
            "email",
            "address",
            "send Maria's number to Nikos",
            "remind me",
            "remind me to call mum",
            "remind me to call mum at 5",
            "remind me to do it at 17:00",
            "remind me what we talked about",
            "remind me to call mum at 25:00",
            "remind me every day at 9:00 to drink water",
            "remind me to call mum when I get home",
        ] {
            assert_eq!(asked(said), None, "{said}");
        }
    }

    #[test]
    fn answers_are_sentences_in_both_languages() {
        assert_eq!(clock(EN, "Monday 2026-12-28 14:05").unwrap(), "It is 14:05 on Monday 28 December.");
        assert_eq!(clock(EL, "Monday 2026-12-28 14:05").unwrap(), "Είναι 14:05, Δευτέρα 28 Δεκεμβρίου.");
        assert!(clock(EN, &iliada_bundle::day_and_time()).is_some(), "it is written as it is read");
        let half = Hours { hours_24: false, ..EN };
        assert_eq!(clock(half, "Monday 2026-12-28 14:05").unwrap(), "It is 2:05 PM on Monday 28 December.");
        assert_eq!(will_remind(half, "Timer", "Monday 2026-12-28 17:00"), "The timer rings at 5:00 PM.");
        assert_eq!(agenda(EN, "friday", &[]), "On Friday there is nothing in the calendar on this computer.");
        let events = [
            json!({ "from": null, "to": null, "title": "Trip", "place": "" }),
            json!({ "from": "14:00", "to": "15:00", "title": "Dentist", "place": "Main St" }),
        ];
        assert_eq!(agenda(EN, "today", &events), "Today:\n- all day Trip\n- 14:00-15:00 Dentist (Main St)");
        assert_eq!(agenda(EL, "tomorrow", &events[1..]), "Αύριο: 14:00-15:00 Dentist (Main St)");
        let found =
            json!([{ "name": "Maria", "details": [["mobile", "694"], ["email", "m@x"], ["work phone", "210"]] }]);
        let q = quick::parse("what is Maria's number?").unwrap();
        let result = Value::from(known(&found, "phone"));
        assert_eq!(answer(false, &q, &result), "Maria: mobile 694\nMaria: work phone 210");
        assert_eq!(answer(true, &q, &result), "Maria: κινητό 694\nMaria: τηλέφωνο εργασίας 210");
        assert!(known(&found, "birthday").is_empty());
    }
}
