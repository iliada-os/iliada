//! "What time is it in Tokyo?"

use chrono::{DateTime, Local, Utc};
use chrono_tz::{TZ_VARIANTS, Tz};
use iliada_types::hours::Hours;
use serde_json::{Value, json};

use crate::quick::{before, first, is};

/// Places the list of time zones has no city for, and what they are called in
/// Greek. The rest ("Tokyo", "New York") are in the list.
const PLACES: &[(&str, &[&str])] = &[
    ("Europe/Athens", &["Greece", "Thessaloniki", "Ελλάδα", "Αθήνα", "Θεσσαλονίκη"]),
    ("Asia/Nicosia", &["Cyprus", "Limassol", "Κύπρο", "Λευκωσία", "Λεμεσό"]),
    ("Europe/London", &["England", "UK", "the UK", "Scotland", "Λονδίνο", "Αγγλία", "Ηνωμένο Βασίλειο"]),
    ("Europe/Dublin", &["Ireland", "Δουβλίνο", "Ιρλανδία"]),
    ("Europe/Paris", &["France", "Παρίσι", "Γαλλία"]),
    ("Europe/Berlin", &["Germany", "Munich", "Frankfurt", "Hamburg", "Βερολίνο", "Μόναχο", "Γερμανία"]),
    ("Europe/Rome", &["Italy", "Milan", "Ρώμη", "Μιλάνο", "Ιταλία"]),
    ("Europe/Madrid", &["Spain", "Barcelona", "Μαδρίτη", "Βαρκελώνη", "Ισπανία"]),
    ("Europe/Lisbon", &["Portugal", "Λισαβόνα", "Πορτογαλία"]),
    ("Europe/Amsterdam", &["the Netherlands", "Netherlands", "Άμστερνταμ", "Ολλανδία"]),
    ("Europe/Brussels", &["Belgium", "Βρυξέλλες", "Βέλγιο"]),
    ("Europe/Zurich", &["Switzerland", "Geneva", "Ζυρίχη", "Γενεύη", "Ελβετία"]),
    ("Europe/Vienna", &["Austria", "Βιέννη", "Αυστρία"]),
    ("Europe/Stockholm", &["Sweden", "Στοκχόλμη", "Σουηδία"]),
    ("Europe/Istanbul", &["Turkey", "Κωνσταντινούπολη", "Τουρκία"]),
    ("Europe/Moscow", &["Μόσχα"]),
    ("Africa/Cairo", &["Egypt", "Κάιρο", "Αίγυπτο"]),
    ("Asia/Dubai", &["Abu Dhabi", "Ντουμπάι"]),
    ("Asia/Kolkata", &["India", "Mumbai", "Delhi", "New Delhi", "Bangalore", "Ινδία"]),
    ("Asia/Shanghai", &["China", "Beijing", "Κίνα", "Πεκίνο", "Σαγκάη"]),
    ("Asia/Hong_Kong", &["Χονγκ Κονγκ"]),
    ("Asia/Singapore", &["Σιγκαπούρη"]),
    ("Asia/Tokyo", &["Japan", "Osaka", "Kyoto", "Τόκιο", "Ιαπωνία"]),
    ("Asia/Seoul", &["South Korea", "Korea", "Σεούλ", "Κορέα"]),
    ("Australia/Sydney", &["Canberra", "Σίδνεϊ"]),
    ("Australia/Melbourne", &["Μελβούρνη"]),
    ("Pacific/Auckland", &["New Zealand", "Νέα Ζηλανδία"]),
    ("America/New_York", &["NYC", "Boston", "Washington", "Miami", "Atlanta", "Νέα Υόρκη", "Βοστώνη", "Ουάσιγκτον"]),
    ("America/Chicago", &["Texas", "Houston", "Dallas", "Austin", "Σικάγο"]),
    (
        "America/Los_Angeles",
        &["LA", "California", "San Francisco", "Seattle", "Las Vegas", "Λος Άντζελες", "Καλιφόρνια", "Σαν Φρανσίσκο"],
    ),
    ("America/Toronto", &["Montreal", "Ottawa", "Τορόντο"]),
    ("UTC", &["UTC", "GMT"]),
];

fn zone(place: &str) -> Option<Tz> {
    let named = PLACES.iter().find(|(_, names)| is(place, names)).and_then(|(zone, _)| zone.parse().ok());
    // Only real places: the list also has "EST" and "Etc/GMT+3".
    let city = |tz: &&Tz| {
        tz.name().split_once('/').is_some_and(|(area, rest)| {
            area != "Etc" && is(place, &[&rest.rsplit('/').next().unwrap_or(rest).replace('_', " ")])
        })
    };
    named.or_else(|| TZ_VARIANTS.iter().find(city).copied())
}

/// What is asked, for the clock: the place as it was said and its time zone.
pub(crate) fn asked(text: &str) -> Option<Value> {
    const ENGLISH: [&str; 7] = [
        "what time is it in",
        "what's the time in",
        "what is the time in",
        "what's the current time in",
        "current time in",
        "the time in",
        "time in",
    ];
    let greek = || first(first(text, &["τι ώρα είναι", "τι ώρα έχουν", "ώρα"])?, &IN);
    const IN: [&str; 7] = ["στο", "στη", "στην", "στον", "στις", "στα", "στους"];
    let place = first(text, &ENGLISH).or_else(greek)?;
    let place = ["right now", "now", "τώρα"].iter().find_map(|w| before(place, w)).unwrap_or(place).trim();
    Some(json!({ "zone": zone(place)?.name(), "place": written(place) }))
}

/// "new york" as a name is written; "NYC" stays.
fn written(place: &str) -> String {
    let word = |w: &str| {
        let mut letters = w.chars();
        letters.next().map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
    };
    place.split_whitespace().map(word).collect::<Vec<_>>().join(" ")
}

pub(crate) fn look(name: &str) -> Value {
    name.parse().map_or(Value::Null, |zone| there(Utc::now(), Local::now().date_naive(), zone))
}

fn there(now: DateTime<Utc>, today: chrono::NaiveDate, zone: Tz) -> Value {
    let there = now.with_timezone(&zone);
    let days = (there.date_naive() - today).num_days();
    json!({ "time": there.format("%H:%M").to_string(), "days_from_here": days })
}

pub(crate) fn answer(hours: Hours, place: &str, result: &Value) -> String {
    let time = hours.write(result["time"].as_str().unwrap_or_default());
    match (hours.el, result["days_from_here"].as_i64().unwrap_or_default()) {
        (false, 1) => format!("It is {time} in {place}, already tomorrow."),
        (false, -1) => format!("It is {time} in {place}, still yesterday."),
        (false, _) => format!("It is {time} in {place}."),
        (true, 1) => format!("{place}: {time}, είναι ήδη αύριο."),
        (true, -1) => format!("{place}: {time}, είναι ακόμη χθες."),
        (true, _) => format!("{place}: {time}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_known_in_english_and_greek() {
        let of = |said: &str| asked(said).map(|a| (a["zone"].as_str().unwrap().to_owned(), a["place"].clone()));
        for (said, zone, place) in [
            ("what time is it in tokyo", "Asia/Tokyo", "Tokyo"),
            ("What's the time in new york right now", "America/New_York", "New York"),
            ("time in San Francisco", "America/Los_Angeles", "San Francisco"),
            ("what time is it in Buenos Aires", "America/Argentina/Buenos_Aires", "Buenos Aires"),
            ("τι ώρα είναι στη Νέα Υόρκη", "America/New_York", "Νέα Υόρκη"),
            ("τι ωρα ειναι στο τοκιο τώρα", "Asia/Tokyo", "Τοκιο"),
        ] {
            assert_eq!(of(said), Some((zone.to_owned(), json!(place))), "{said}");
        }
        for said in ["what time is it", "time in a meeting", "what time is it in GMT+3", "τι ώρα είναι", "ώρα"]
        {
            assert_eq!(asked(said), None, "{said}");
        }
        for (zone, _) in PLACES {
            assert!(zone.parse::<Tz>().is_ok(), "{zone}");
        }
    }

    #[test]
    fn it_says_when_it_is_another_day_there() {
        let now: DateTime<Utc> = "2027-01-01T20:52:00Z".parse().unwrap();
        let here = "2027-01-01".parse().unwrap();
        let (en, el) = (Hours { hours_24: true, el: false }, Hours { hours_24: true, el: true });
        let tokyo = there(now, here, Tz::Asia__Tokyo);
        assert_eq!(answer(en, "Tokyo", &tokyo), "It is 05:52 in Tokyo, already tomorrow.");
        assert_eq!(answer(el, "Τόκιο", &tokyo), "Τόκιο: 05:52, είναι ήδη αύριο.");
        let paris = there(now, here, Tz::Europe__Paris);
        assert_eq!(answer(Hours { hours_24: false, el: false }, "Paris", &paris), "It is 9:52 PM in Paris.");
    }
}
