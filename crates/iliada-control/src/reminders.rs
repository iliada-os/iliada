//! Reminds of what is in the calendar: ten minutes before an event, at nine
//! in the morning for one that takes the whole day, and exactly then for a
//! reminder (an event without a length). Runs in Homer's
//! service, which is there as long as the desktop is.

use std::time::{Duration, SystemTime};

use chrono::{Local, NaiveDateTime, TimeDelta};

use iliada_types::hours::Hours;

use crate::calendar::{Calendar, Time, is_timer};

const BEFORE: TimeDelta = TimeDelta::minutes(10);
/// Whole days begin at midnight; people do not.
const MORNING: TimeDelta = TimeDelta::hours(9);
/// How far back to look after a start or a sleep, for what is still on.
const MISSED: TimeDelta = TimeDelta::hours(24);
const LOOK: Duration = Duration::from_secs(5);

fn remind_at(t: &Time) -> NaiveDateTime {
    match () {
        () if t.days => t.start + MORNING,
        () if t.is_reminder() => t.start,
        () => t.start - BEFORE,
    }
}

/// Those to remind of now, if the last look was at `last`.
fn due(times: &[Time], last: NaiveDateTime, now: NaiveDateTime) -> Vec<&Time> {
    let last = last.max(now - MISSED);
    // A reminder is good until it was said.
    let over = |t: &Time| !t.is_reminder() && t.end <= now;
    times.iter().filter(|t| remind_at(t) > last && remind_at(t) <= now && !over(t)).collect()
}

/// "In 10 minutes, at 14:00", and the place.
fn said(t: &Time, now: NaiveDateTime, hours: Hours) -> String {
    // A minute that has begun counts.
    let minutes = ((t.start - now).num_seconds() + 59).div_euclid(60);
    let at = hours.write(&t.start.format("%H:%M").to_string());
    let when = match (t.days, hours.el, minutes) {
        (true, false, _) => "Today".to_owned(),
        (true, true, _) => "Σήμερα".to_owned(),
        (_, _, 0..) if t.is_reminder() => at,
        (_, false, _) if t.is_reminder() => format!("It was for {at}"),
        (_, true, _) if t.is_reminder() => format!("Ήταν για τις {at}"),
        (_, false, 2..) => format!("In {minutes} minutes, at {at}"),
        (_, true, 2..) => format!("Σε {minutes} λεπτά, στις {at}"),
        (_, false, 0..=1) => format!("Now, at {at}"),
        (_, true, 0..=1) => format!("Τώρα, στις {at}"),
        (_, false, _) => format!("Started at {at}"),
        (_, true, _) => format!("Ξεκίνησε στις {at}"),
    };
    // A notification's text may hold markup; a place is only a place.
    let place = t.place.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    if place.is_empty() { when } else { format!("{when}\n{place}") }
}

#[derive(Debug)]
pub struct Reminders {
    calendar: Calendar,
    last: NaiveDateTime,
    /// Those already said, for what is added too late for ten minutes before:
    /// that is said as it starts.
    told: Vec<(NaiveDateTime, String)>,
    /// What is on around now, and when and from which calendar it was read.
    read: Option<(NaiveDateTime, Option<SystemTime>, Vec<Time>)>,
}

impl Reminders {
    /// `last`: when this last looked, before the service started again.
    pub fn new(calendar: Calendar, last: Option<NaiveDateTime>, now: NaiveDateTime) -> Self {
        Self { calendar, last: last.filter(|l| *l <= now).unwrap_or(now - MISSED), told: Vec::new(), read: None }
    }

    /// What to show now: title and text.
    pub fn look(&mut self, now: NaiveDateTime, hours: Hours) -> Vec<(String, String)> {
        // The calendar is read again when it changed, and every hour.
        let changed = self.calendar.changed();
        let fresh = |r: &(NaiveDateTime, Option<SystemTime>, Vec<Time>)| {
            r.1 == changed && now >= r.0 && now - r.0 < TimeDelta::hours(1)
        };
        if !self.read.as_ref().is_some_and(fresh) {
            let today = now.date();
            let to = today.checked_add_days(chrono::Days::new(2)).unwrap_or(today);
            self.read = Some((now, changed, self.calendar.between(today.pred_opt().unwrap_or(today), to)));
        }
        let times = self.read.as_ref().map(|r| r.2.as_slice()).unwrap_or_default();
        let mut all = due(times, self.last, now);
        // One that is over by now was slept through.
        all.extend(times.iter().filter(|t| !t.days && t.start > self.last && t.start <= now && t.end > now));
        self.told.retain(|(start, _)| now - *start < TimeDelta::days(1));
        self.last = now;
        let mut out = Vec::new();
        for t in all {
            let one = (t.start, t.title.clone());
            if !self.told.contains(&one) {
                out.push((t.title.clone(), said(t, now, hours)));
                self.told.push(one);
            }
        }
        out
    }
}

/// A timer rings like an alarm clock; the rest has the usual tone.
fn tone(title: &str) -> Option<&'static str> {
    is_timer(title).then_some("--hint=string:sound-name:alarm-clock-elapsed")
}

const FORM: &str = "%Y-%m-%dT%H:%M:%S";

/// Until the session ends.
pub fn run(calendar: Calendar, note: &std::path::Path) {
    let last = std::fs::read_to_string(note).ok();
    let last = last.and_then(|t| NaiveDateTime::parse_from_str(t.trim(), FORM).ok());
    let mut reminders = Reminders::new(calendar, last, Local::now().naive_local());
    let mut noted: Option<NaiveDateTime> = None;
    loop {
        let now = Local::now().naive_local();
        let all = reminders.look(now, Hours::of_the_computer());
        // Before they are shown: rather once too few than again and again.
        // Otherwise seldom, as this is on the disk.
        if !all.is_empty() || noted.is_none_or(|n| now < n || now - n > TimeDelta::minutes(5)) {
            let _ = note.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(note, now.format(FORM).to_string());
            noted = Some(now);
        }
        for (title, text) in &all {
            // Until it is closed ("0"): the person may be in another room.
            let shown = std::process::Command::new("notify-send")
                .args(["--app-name=Calendar", "--icon=org.iliada.Calendar", "--expire-time", "0"])
                .args(tone(title))
                .args(["--", title, text])
                .status();
            if !shown.is_ok_and(|s| s.success()) {
                tracing::warn!("a reminder could not be shown");
            }
        }
        if all.iter().any(|(title, _)| is_timer(title)) {
            reminders.calendar.clear_timers(now);
        }
        std::thread::sleep(LOOK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: Hours = Hours { hours_24: true, el: false };
    const EL: Hours = Hours { hours_24: true, el: true };

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(&format!("2026-01-05T{text}"), FORM).unwrap()
    }

    fn time(from: &str, to: &str) -> Time {
        Time { start: at(from), end: at(to), days: false, title: "Dentist".into(), place: String::new() }
    }

    #[test]
    fn each_event_is_reminded_of_once() {
        let times = [time("14:00:00", "15:00:00")];
        let mut n = 0;
        let mut now = at("13:00:00");
        while now < at("16:00:00") {
            let next = now + TimeDelta::seconds(15);
            let found = due(&times, now, next);
            if !found.is_empty() {
                n += 1;
                assert_eq!(said(found[0], next, EN), "In 10 minutes, at 14:00");
                assert_eq!(said(found[0], next, EL), "Σε 10 λεπτά, στις 14:00");
            }
            now = next;
        }
        assert_eq!(n, 1);
    }

    #[test]
    fn what_was_slept_through_is_said_if_it_is_still_on() {
        let times = [time("14:00:00", "15:00:00")];
        let after = |now| due(&times, at("09:00:00"), at(now)).first().map(|t| said(t, at(now), EN));
        assert_eq!(after("13:55:00").as_deref(), Some("In 5 minutes, at 14:00"));
        assert_eq!(after("14:00:00").as_deref(), Some("Now, at 14:00"));
        assert_eq!(after("14:20:00").as_deref(), Some("Started at 14:00"));
        assert_eq!(after("15:00:00"), None);
        let day = Time { days: true, ..time("00:00:00", "23:59:59") };
        assert!(due(std::slice::from_ref(&day), at("08:00:00"), at("08:59:59")).is_empty());
        assert_eq!(said(due(&[day], at("08:59:59"), at("09:00:00"))[0], at("09:00:00"), EN), "Today");
    }

    #[test]
    fn a_reminder_comes_exactly_then_or_late_but_comes() {
        let one = [time("17:00:00", "17:00:00")];
        let after = |last, now| due(&one, at(last), at(now)).first().map(|t| said(t, at(now), EN));
        assert_eq!(after("16:40:00", "16:59:59"), None);
        assert_eq!(after("16:59:50", "17:00:05").as_deref(), Some("17:00"));
        assert_eq!(after("16:00:00", "19:30:00").as_deref(), Some("It was for 17:00"), "after a sleep");
        assert_eq!(after("17:00:00", "17:00:15"), None, "once");
        let half = Hours { hours_24: false, ..EN };
        assert_eq!(said(&one[0], at("17:00:00"), half), "5:00 PM", "as the clock in the top bar");
    }

    #[test]
    fn a_timer_rings_like_an_alarm() {
        for title in ["Timer", "Timer: the eggs", "Χρονόμετρο"] {
            assert!(tone(title).is_some_and(|t| t.ends_with(":alarm-clock-elapsed")), "{title}");
        }
        assert!(tone("Dentist").is_none() && tone("Timers for the kitchen").is_none());
    }

    #[test]
    fn a_new_event_is_seen_and_a_place_is_no_markup() {
        let t = tempfile::tempdir().unwrap();
        let calendar = || Calendar::new(t.path(), t.path(), &t.path().join("Trash")).unwrap();
        let now = Local::now().naive_local();
        let mut r = Reminders::new(calendar(), None, now);
        assert!(r.look(now, EN).is_empty());
        let when = (now + TimeDelta::minutes(8)).format("%Y-%m-%d %H:%M").to_string();
        let add = ["add", "Call", &when, "place=<b>A&B</b>"].map(str::to_owned);
        calendar().run(&add).unwrap();
        // Too late for ten minutes before: as it starts.
        assert!(r.look(now + TimeDelta::seconds(15), EN).is_empty());
        let now = now + TimeDelta::minutes(8);
        let said = r.look(now, EN);
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(said[0].0, "Call");
        assert!(said[0].1.ends_with("\n&lt;b&gt;A&amp;B&lt;/b&gt;"), "{said:?}");
        assert!(r.look(now + TimeDelta::seconds(15), EN).is_empty(), "once");
        // The service starts again: not a second time.
        assert!(Reminders::new(calendar(), Some(now), now).look(now + TimeDelta::seconds(5), EN).is_empty());
        // Ten minutes before was enough: not again as it starts.
        let mut r = Reminders::new(calendar(), Some(now - TimeDelta::minutes(20)), now - TimeDelta::minutes(20));
        let looks = (0..100).map(|i| now - TimeDelta::minutes(20) + TimeDelta::seconds(15 * i));
        assert_eq!(looks.map(|at| r.look(at, EN).len()).sum::<usize>(), 1);
    }
}
