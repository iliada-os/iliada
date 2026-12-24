//! The top bar's clock, as chosen in Settings, Date & time: 24-hour or not,
//! with or without the date, the day of the week and the seconds. The
//! settings are the ones COSMIC's own clock had.

use chrono::{Datelike, NaiveDateTime, Timelike};
use cosmic::cosmic_config::{Config, ConfigGet};

use crate::fl;

const CONFIG: &str = "com.system76.CosmicAppletTime";

/// Places that write the time with AM and PM. Settings starts from the
/// same rule until someone chooses.
const TWELVE_HOUR: &[&str] = &["US", "CA", "AU", "NZ", "IN", "PH", "PK", "BD", "EG", "SA", "CO", "MY"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    pub hours_24: bool,
    pub seconds: bool,
    pub weekday: bool,
    pub date: bool,
}

impl Clock {
    /// What the person chose, with Settings' defaults for the rest.
    pub fn load() -> Self {
        let config = Config::new(CONFIG, 1).ok();
        let get = |key: &str, default: bool| config.as_ref().and_then(|c| c.get(key).ok()).unwrap_or(default);
        Clock {
            hours_24: get("military_time", hours_24_in(&locale())),
            seconds: get("show_seconds", false),
            weekday: get("show_weekday", false),
            date: get("show_date_in_top_panel", true),
        }
    }

    /// "Wed Dec 23 10:52 PM".
    pub fn show(self, t: NaiveDateTime) -> String {
        let mut parts = Vec::new();
        let nth = |names: String, i: u32| names.split(' ').nth(i as usize).unwrap_or_default().to_owned();
        if self.weekday {
            parts.push(nth(fl!("clock-weekdays"), t.weekday().num_days_from_monday()));
        }
        if self.date {
            // As text: a number would be written with the language's marks.
            parts.push(fl!("clock-date", month = nth(fl!("clock-months"), t.month0()), day = t.day().to_string()));
        }
        parts.push(self.time(t));
        parts.join(" ")
    }

    fn time(self, t: NaiveDateTime) -> String {
        let (pm, hour_12) = t.hour12();
        let mut time = if self.hours_24 {
            format!("{:02}:{:02}", t.hour(), t.minute())
        } else {
            format!("{hour_12}:{:02}", t.minute())
        };
        if self.seconds {
            time.push_str(&format!(":{:02}", t.second()));
        }
        if !self.hours_24 {
            time.push(' ');
            time.push_str(&if pm { fl!("clock-pm") } else { fl!("clock-am") });
        }
        time
    }
}

fn locale() -> String {
    ["LC_ALL", "LC_TIME", "LANG"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|l| !l.is_empty()))
        .unwrap_or_default()
}

fn hours_24_in(locale: &str) -> bool {
    let place = locale.split('.').next().and_then(|l| l.split_once('_')).map_or("", |(_, place)| place);
    !TWELVE_HOUR.contains(&place)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: u32, minute: u32) -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 23).unwrap().and_hms_opt(hour, minute, 7).unwrap()
    }

    #[test]
    fn the_time_as_chosen() {
        let day = Clock { hours_24: true, seconds: false, weekday: false, date: false };
        assert_eq!(day.time(at(22, 5)), "22:05");
        assert_eq!(Clock { seconds: true, ..day }.time(at(7, 5)), "07:05:07");
        let half = Clock { hours_24: false, ..day };
        assert!(half.time(at(22, 5)).starts_with("10:05 "));
        assert!(half.time(at(0, 5)).starts_with("12:05 "), "midnight is 12, not 0");
        assert_ne!(half.time(at(0, 5)), half.time(at(12, 5)));
    }

    #[test]
    fn the_place_decides_until_someone_chooses() {
        assert!(!hours_24_in("en_US.UTF-8"));
        assert!(hours_24_in("el_GR.UTF-8"));
        assert!(hours_24_in("en_GB.UTF-8"));
        assert!(hours_24_in("C.UTF-8") && hours_24_in(""));
    }

    #[test]
    fn a_name_for_every_day_and_month() {
        for lang in ["en", "el"] {
            let text = std::fs::read_to_string(format!(
                "{}/i18n/{lang}/iliada-notification-center.ftl",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap();
            let count = |key: &str| {
                let line = text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(" = ")).unwrap();
                line.split(' ').count()
            };
            assert_eq!((count("clock-weekdays"), count("clock-months")), (7, 12), "{lang}");
        }
    }
}
