//! Reminds of what is in the calendar: ten minutes before an event, at nine
//! in the morning for one that takes the whole day, and exactly then for a
//! reminder (an event without a length). Runs in Homer's
//! service, which is there as long as the desktop is.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use chrono::{Local, NaiveDateTime, TimeDelta};

use iliada_types::hours::Hours;

use crate::calendar::{Calendar, Time, rings};
use crate::ring::{self, Ended};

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

/// Until it is closed ("0"): the person may be in another room.
fn show(title: &str, text: &str) {
    let shown = std::process::Command::new("notify-send")
        .args(["--app-name=Calendar", "--icon=org.iliada.Calendar", "--expire-time", "0", "--", title, text])
        .status();
    if !shown.is_ok_and(|s| s.success()) {
        tracing::warn!("a reminder could not be shown");
    }
}

/// Those that ring now, and those that rang while the computer was off or
/// asleep: too late to make a noise.
fn to_ring(all: Vec<(NaiveDateTime, PathBuf, String)>, now: NaiveDateTime) -> [Vec<(PathBuf, String)>; 2] {
    let longest = TimeDelta::from_std(ring::LONGEST).unwrap_or_default();
    let over = all.into_iter().filter(|(at, ..)| *at <= now);
    let (now_on, late): (Vec<_>, Vec<_>) = over.partition(|(at, ..)| now - *at < longest);
    [now_on, late].map(|l| l.into_iter().map(|(_, path, title)| (path, title)).collect())
}

const FORM: &str = "%Y-%m-%dT%H:%M:%S";

/// How long to wait before the next look: until something rings, if that is
/// sooner. A timer that ends a few seconds late is wrong.
fn wait(next: Option<NaiveDateTime>, now: NaiveDateTime) -> Duration {
    // A little more, as a look just before it finds nothing.
    let left = next.and_then(|at| (at - now + TimeDelta::milliseconds(20)).to_std().ok());
    left.map_or(LOOK, |left| left.min(LOOK))
}

/// Until the session ends.
pub fn run(calendar: Calendar, note: &std::path::Path) {
    let last = std::fs::read_to_string(note).ok();
    let last = last.and_then(|t| NaiveDateTime::parse_from_str(t.trim(), FORM).ok());
    let mut reminders = Reminders::new(calendar, last, Local::now().naive_local());
    let mut noted: Option<NaiveDateTime> = None;
    // Those that rang when the service ended.
    reminders.calendar.clear_rung(reminders.last);
    // When the calendar last changed, and what the computer wakes up for.
    let mut waking: Option<(Option<SystemTime>, Option<NaiveDateTime>)> = None;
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
        let hours = Hours::of_the_computer();
        let mut loud = Vec::new();
        if all.iter().any(|(title, _)| rings(title)) {
            let [now_on, late] = to_ring(reminders.calendar.ringing(), now);
            late.iter().for_each(|(path, _)| drop(std::fs::remove_file(path)));
            loud = now_on;
        }
        for (title, text) in all {
            let Some(i) = loud.iter().position(|(_, t)| *t == title) else {
                show(&title, &text);
                continue;
            };
            let (path, _) = loud.remove(i);
            // The next one may come while this one rings.
            std::thread::spawn(move || {
                match ring::ring(&title, &text, hours.el, &path) {
                    Ok(Ended::Closed | Ended::Stopped) => {}
                    // Nobody came, or it is in the Notification Center at least.
                    Ok(Ended::TooLong | Ended::NotShown) | Err(_) => show(&title, &text),
                }
                let _ = std::fs::remove_file(&path);
            });
        }
        let changed = reminders.calendar.changed();
        // Also when one rings: another may come before it is stopped.
        if waking.is_none_or(|(seen, next)| seen != changed || next.is_some_and(|at| at <= now)) {
            let next = reminders.calendar.ringing().into_iter().map(|(at, ..)| at).filter(|at| *at > now).min();
            if waking.map(|(_, set)| set) != Some(next) {
                ring::wake_at(next);
            }
            waking = Some((changed, next));
        }
        let next = waking.and_then(|(_, next)| next);
        std::thread::sleep(wait(next, Local::now().naive_local()));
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
    fn what_rings_is_on_time() {
        let now = at("14:00:00");
        assert_eq!(wait(None, now), LOOK);
        assert_eq!(wait(Some(at("15:00:00")), now), LOOK);
        assert_eq!(wait(Some(at("14:00:02")), now), Duration::from_millis(2020));
        assert_eq!(wait(Some(at("13:59:00")), now), LOOK, "it rang");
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
    fn what_rang_hours_ago_makes_no_noise() {
        let one = |time, title: &str| (at(time), PathBuf::from(title), title.to_owned());
        let all = vec![one("07:00:00", "Alarm"), one("09:55:00", "Timer"), one("10:30:00", "Timer: tea")];
        let [now_on, late] = to_ring(all, at("10:00:00"));
        let titles = |l: Vec<(PathBuf, String)>| l.into_iter().map(|(_, t)| t).collect::<Vec<_>>();
        assert_eq!((titles(now_on), titles(late)), (vec!["Timer".to_owned()], vec!["Alarm".to_owned()]));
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
