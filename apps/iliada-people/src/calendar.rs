//! What the Calendar window shows: a month, and what is on each day.

use std::collections::BTreeMap;

use chrono::{Datelike, Days, Months, NaiveDate, NaiveTime, Weekday};
use iliada_notification_center::clock::Clock;
use serde_json::Value;

use crate::fl;
use crate::i18n::LANGUAGE_LOADER;

/// Six weeks: every month fits.
pub const SHOWN: u32 = 42;

/// Something that is on, on one day.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct On {
    pub id: String,
    /// Not there when it began on another day.
    pub from: Option<NaiveTime>,
    pub to: Option<NaiveTime>,
    pub whole_day: bool,
    pub title: String,
    pub place: String,
    pub repeats: bool,
}

pub type Busy = BTreeMap<NaiveDate, Vec<On>>;

/// The answer of `iliada-control calendar json-days`.
pub fn read(json: &str) -> Busy {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let hour = |v: &Value| v.as_str().and_then(|t| NaiveTime::parse_from_str(t, "%H:%M").ok());
    let one = |v: &Value| On {
        id: text(&v["id"]),
        from: hour(&v["from"]),
        to: hour(&v["to"]),
        whole_day: v["whole_day"] == true,
        title: text(&v["title"]),
        place: text(&v["place"]),
        repeats: v["repeats"] == true,
    };
    let all: Value = serde_json::from_str(json).unwrap_or_default();
    let day = |v: &Value| {
        let day = v["day"].as_str()?.parse().ok()?;
        Some((day, v["on"].as_array()?.iter().map(one).collect()))
    };
    all.as_array().into_iter().flatten().filter_map(day).collect()
}

/// "14:00-15:00" as the bar's clock writes it, or that it is all day, and
/// whether it is on again.
pub fn when(on: &On, clock: Clock) -> String {
    let clock = Clock { seconds: false, weekday: false, date: false, ..clock };
    let said = |t: NaiveTime| clock.show(NaiveDate::default().and_time(t));
    let hours = match (on.from, on.to) {
        (Some(from), Some(to)) if from == to => said(from),
        (Some(from), Some(to)) => format!("{}-{}", said(from), said(to)),
        (Some(from), None) => fl!("from-hour", hour = said(from)),
        (None, Some(to)) => fl!("until-hour", hour = said(to)),
        (None, None) => fl!("all-day"),
    };
    if on.repeats { format!("{hours}, {}", fl!("repeats")) } else { hours }
}

/// The first day of the week in this locale, where it is not Monday.
pub fn week_starts(locale: &str) -> Weekday {
    let country = locale.split(['.', '@']).next().and_then(|l| l.split_once('_')).map(|(_, c)| c);
    match country {
        Some("US" | "CA" | "MX" | "BR" | "JP" | "IN" | "IL" | "PH" | "TW" | "KR" | "ZA") => Weekday::Sun,
        Some("EG" | "SA" | "AE") => Weekday::Sat,
        _ => Weekday::Mon,
    }
}

/// The day at the top left when this month is shown.
pub fn first_shown(month: NaiveDate, week: Weekday) -> NaiveDate {
    let first = month.with_day(1).unwrap_or(month);
    first.week(week).checked_first_day().unwrap_or(first)
}

/// Another month: the same day of it, or its last one.
pub fn months_away(day: NaiveDate, months: i32) -> NaiveDate {
    let n = Months::new(months.unsigned_abs());
    let there = if months < 0 { day.checked_sub_months(n) } else { day.checked_add_months(n) };
    // The years `iliada-control calendar` knows.
    there.filter(|d| (1901..2199).contains(&d.year())).unwrap_or(day)
}

fn word(list: String, i: u32) -> String {
    list.split(' ').nth(i as usize).unwrap_or_default().to_owned()
}

/// "December 2026".
pub fn month_name(month: NaiveDate) -> String {
    format!("{} {}", word(fl!("months"), month.month0()), month.year())
}

/// "Monday 28 December".
pub fn day_name(day: NaiveDate, today: NaiveDate) -> String {
    let weekday = word(fl!("weekdays"), day.weekday().num_days_from_monday());
    let name = format!("{weekday} {} {}", day.day(), word(fl!("months-of"), day.month0()));
    match () {
        () if day == today => fl!("today-is", day = name),
        () if Some(day) == today.checked_add_days(Days::new(1)) => fl!("tomorrow-is", day = name),
        () => name,
    }
}

/// "Mon", the first letters of each day of the week.
pub fn weekday_name(day: NaiveDate) -> String {
    word(fl!("weekdays-short"), day.weekday().num_days_from_monday())
}

/// How often, as `iliada-control calendar` calls it. The first is once.
pub const REPEATS: [&str; 5] = ["", "daily", "weekly", "monthly", "yearly"];

pub fn repeats() -> Vec<String> {
    ["repeat-never", "repeat-daily", "repeat-weekly", "repeat-monthly", "repeat-yearly"]
        .map(|id| LANGUAGE_LOADER.get(id))
        .to_vec()
}

/// "14", "14:00", "2 pm", "2:30μμ" → "14:00".
pub fn hour(text: &str) -> Option<String> {
    let low = text.trim().to_lowercase().replace('.', ":");
    let low = low.trim_end_matches(':');
    let half = [("am", 0), ("a:m", 0), ("πμ", 0), ("π:μ", 0), ("pm", 12), ("p:m", 12), ("μμ", 12), ("μ:μ", 12)]
        .iter()
        .find_map(|(end, more)| Some((low.strip_suffix(end)?.trim(), *more)));
    let (digits, more) = half.map_or((low, None), |(d, more)| (d, Some(more)));
    let (h, m) = digits.split_once(':').unwrap_or((digits, "00"));
    if m.len() != 2 || !digits.chars().all(|c| c.is_ascii_digit() || c == ':') {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    let h = match more {
        Some(_) if !(1..=12).contains(&h) => return None,
        Some(more) => h % 12 + more,
        None => h,
    };
    NaiveTime::from_hms_opt(h, m, 0).map(|t| t.format("%H:%M").to_string())
}

/// The box of the form that something is wrong with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrong {
    Title,
    From,
    To,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Form {
    pub day: NaiveDate,
    pub title: String,
    pub whole_day: bool,
    pub from: String,
    pub to: String,
    pub place: String,
    /// In [`REPEATS`].
    pub repeat: usize,
}

impl Form {
    /// What `iliada-control calendar` is asked to do.
    pub fn request(&self) -> Result<Vec<String>, Wrong> {
        if self.title.trim().is_empty() {
            return Err(Wrong::Title);
        }
        let mut args = vec!["add".to_owned(), self.title.trim().to_owned()];
        if self.whole_day {
            args.push(self.day.to_string());
        } else {
            let from = hour(&self.from).ok_or(Wrong::From)?;
            args.push(format!("{} {from}", self.day));
            if !self.to.trim().is_empty() {
                args.push(format!("until={}", hour(&self.to).ok_or(Wrong::To)?));
            }
        }
        if !self.place.trim().is_empty() {
            args.push(format!("place={}", self.place.trim()));
        }
        if let Some(often) = REPEATS.get(self.repeat).filter(|r| !r.is_empty()) {
            args.push(format!("repeat={often}"));
        }
        Ok(args)
    }
}

/// "12 events from … are in the calendar now." → 12.
pub fn brought(said: &str) -> usize {
    said.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    const CLOCK: Clock = Clock { hours_24: true, seconds: true, weekday: true, date: true };

    #[test]
    fn what_is_on_is_read_and_said() {
        let json = r#"[{"day":"2026-01-06","on":[
            {"id":"a","from":"18:00","to":"19:30","whole_day":false,"title":"Gym","place":"","repeats":true},
            {"id":"b","from":"22:00","to":null,"whole_day":false,"title":"Party","place":"Home","repeats":false}]}]"#;
        let busy = read(json);
        let on = &busy[&day("2026-01-06")];
        assert_eq!((on[0].title.as_str(), on[0].repeats, on[1].place.as_str()), ("Gym", true, "Home"));
        assert_eq!(when(&on[0], CLOCK), format!("18:00-19:30, {}", fl!("repeats")));
        assert_eq!(when(&on[0], Clock { hours_24: false, ..CLOCK }), format!("6:00 PM-7:30 PM, {}", fl!("repeats")));
        assert_eq!(when(&on[1], CLOCK), fl!("from-hour", hour = "22:00"));
        assert_eq!(when(&On { whole_day: true, ..On::default() }, CLOCK), fl!("all-day"));
        let at = NaiveTime::from_hms_opt(9, 0, 0);
        assert_eq!(when(&On { from: at, to: at, ..On::default() }, CLOCK), "09:00", "a reminder does not last");
        assert!(read("").is_empty());
    }

    #[test]
    fn every_day_of_a_month_is_shown() {
        for (month, week, first) in [
            ("2026-12-28", Weekday::Mon, "2026-11-30"),
            ("2026-12-28", Weekday::Sun, "2026-11-29"),
            ("2027-02-01", Weekday::Mon, "2027-02-01"),
            ("2027-05-31", Weekday::Mon, "2027-04-26"),
        ] {
            let shown = first_shown(day(month), week);
            assert_eq!(shown, day(first), "{month}");
            let last = shown + Days::new(u64::from(SHOWN) - 1);
            assert!(last >= months_away(day(month).with_day(1).unwrap(), 1) - Days::new(1));
        }
        assert_eq!(months_away(day("2027-01-31"), 1), day("2027-02-28"));
        assert_eq!(months_away(day("2027-01-31"), -12), day("2026-01-31"));
        assert_eq!(months_away(day("2198-12-05"), 1), day("2198-12-05"), "not past what the calendar knows");
        assert_eq!((week_starts("en_US.UTF-8"), week_starts("el_GR.UTF-8")), (Weekday::Sun, Weekday::Mon));
        assert_eq!(week_starts("C"), Weekday::Mon);
    }

    #[test]
    fn a_day_has_a_name() {
        let today = day("2026-12-28");
        assert_eq!(month_name(today), "December 2026");
        assert_eq!(day_name(day("2027-05-01"), today), "Saturday 1 May");
        assert!(day_name(today, today).contains("Today"));
        for list in [fl!("months"), fl!("months-of")] {
            assert_eq!(list.split(' ').count(), 12);
        }
        assert_eq!((fl!("weekdays").split(' ').count(), fl!("weekdays-short").split(' ').count()), (7, 7));
        assert_eq!(repeats().len(), REPEATS.len());
    }

    #[test]
    fn hours_are_read_as_people_write_them() {
        for (said, is) in [
            ("14:00", "14:00"),
            ("9", "09:00"),
            ("9.30", "09:30"),
            ("2 pm", "14:00"),
            ("2:30 P.M.", "14:30"),
            ("12am", "00:00"),
            ("12 μ.μ.", "12:00"),
            (" 7πμ ", "07:00"),
        ] {
            assert_eq!(hour(said).as_deref(), Some(is), "{said}");
        }
        for bad in ["", "x", "25", "9:5", "14 pm", "0 am", "-1", "9:60", "1:2:30"] {
            assert_eq!(hour(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_event_is_asked_for() {
        let mut form =
            Form { day: day("2026-12-30"), title: " Dentist ".into(), from: "2pm".into(), ..Form::default() };
        assert_eq!(form.request().unwrap(), ["add", "Dentist", "2026-12-30 14:00"]);
        form.to = "15:30".into();
        form.place = "Main St 5".into();
        form.repeat = 2;
        let all = ["add", "Dentist", "2026-12-30 14:00", "until=15:30", "place=Main St 5", "repeat=weekly"];
        assert_eq!(form.request().unwrap(), all);
        form.to = "later".into();
        assert_eq!(form.request(), Err(Wrong::To));
        form.from.clear();
        assert_eq!(form.request(), Err(Wrong::From));
        // The hours do not count for a whole day.
        form.whole_day = true;
        assert_eq!(form.request().unwrap()[2], "2026-12-30");
        form.title = " ".into();
        assert_eq!(form.request(), Err(Wrong::Title));
        assert_eq!(brought("12 events from x.ics are in the calendar now."), 12);
    }
}
