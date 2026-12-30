//! `iliada-control calendar <what> …`: the person's calendar on this
//! computer (nix/intents/calendar.toml). One iCalendar file for each event,
//! in `~/.local/share/iliada/calendar`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, TimeZone, Weekday};
use rrule::{RRule, RRuleSet, Tz, Unvalidated};

use crate::cards::{self, Line, Shelf};
use crate::files::{Files, fold};

/// The most events one answer holds.
const EVENTS: usize = 60;
/// How far ahead `find` looks for the next time.
const AHEAD: u64 = 730;

#[derive(Debug)]
pub struct Calendar {
    shelf: Shelf,
    files: Files,
    trash: PathBuf,
}

/// One event as its file says it.
#[derive(Debug, Clone)]
struct Event {
    title: String,
    place: String,
    start: DateTime<Tz>,
    /// The whole day, or days: no hour.
    days: bool,
    lasts: TimeDelta,
    rule: Option<String>,
    /// Days it also is on, and is not on.
    also: Vec<DateTime<Tz>>,
    except: Vec<DateTime<Tz>>,
    /// It takes the place of this one of a repeating event.
    instead_of: Option<DateTime<Tz>>,
    cancelled: bool,
}

/// One time an event is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Time {
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub days: bool,
    pub title: String,
    pub place: String,
}

/// A wall-clock time there. An hour that the clocks skip is the next one.
fn at(tz: Tz, t: NaiveDateTime) -> DateTime<Tz> {
    tz.from_local_datetime(&t)
        .earliest()
        .or_else(|| tz.from_local_datetime(&(t + TimeDelta::hours(1))).earliest())
        .unwrap_or_else(|| tz.from_utc_datetime(&t))
}

fn here(t: &DateTime<Tz>) -> NaiveDateTime {
    t.with_timezone(&Local).naive_local()
}

/// "20260105T090000Z" or "20260105", and whether it is a day.
fn moment(text: &str, tz: Tz) -> Option<(DateTime<Tz>, bool)> {
    let text = text.trim();
    if let Some(utc) = text.strip_suffix('Z') {
        let t = NaiveDateTime::parse_from_str(utc, "%Y%m%dT%H%M%S").ok()?;
        return Some((Tz::UTC.from_utc_datetime(&t), false));
    }
    if let Ok(t) = NaiveDateTime::parse_from_str(text, "%Y%m%dT%H%M%S") {
        return Some((at(tz, t), false));
    }
    let day = NaiveDate::parse_from_str(text, "%Y%m%d").ok()?;
    Some((at(Tz::LOCAL, day.and_time(NaiveTime::MIN)), true))
}

fn zone(line: &Line) -> Tz {
    // A name that only Outlook knows counts as the time here.
    let named = line.param("TZID").and_then(|z| z.trim_start_matches('/').parse::<chrono_tz::Tz>().ok());
    named.map_or(Tz::LOCAL, Tz::from)
}

/// "PT1H30M", "P1D", "P2W".
fn duration(text: &str) -> Option<TimeDelta> {
    let mut all = TimeDelta::zero();
    let mut n = String::new();
    let mut time = false;
    for c in text.trim().trim_start_matches('+').strip_prefix('P')?.chars() {
        if c.is_ascii_digit() {
            n.push(c);
            continue;
        }
        if c == 'T' {
            time = true;
            continue;
        }
        let k: i64 = n.parse().ok()?;
        n.clear();
        let minutes = match (c, time) {
            ('W', _) => 7 * 24 * 60,
            ('D', _) => 24 * 60,
            ('H', true) => 60,
            ('M', true) => 1,
            ('S', true) => 0,
            _ => return None,
        };
        all = all.checked_add(&TimeDelta::try_minutes(k.checked_mul(minutes)?)?)?;
    }
    Some(all)
}

fn event(lines: &[Line]) -> Option<Event> {
    let of = |name: &str| lines.iter().find(|l| l.name == name);
    let time = |l: &Line| moment(&l.value, zone(l));
    let text = |name| of(name).map(|l| cards::plain(&l.value).replace('\n', " ")).unwrap_or_default();
    let many = |name: &str| -> Vec<DateTime<Tz>> {
        let lines = lines.iter().filter(|l| l.name == name);
        lines.flat_map(|l| l.value.split(',').filter_map(|v| moment(v, zone(l))).map(|m| m.0)).collect()
    };
    let (start, days) = time(of("DTSTART")?)?;
    let until = of("DTEND").and_then(time).map(|(end, _)| end.with_timezone(&start.timezone()) - start);
    let lasts = until.or_else(|| duration(&of("DURATION")?.value));
    let title = text("SUMMARY");
    Some(Event {
        title: if title.is_empty() { "(no title)".into() } else { title },
        place: text("LOCATION"),
        start,
        days,
        lasts: lasts.filter(|l| *l > TimeDelta::zero()).unwrap_or(TimeDelta::days(i64::from(days))),
        rule: of("RRULE").map(|l| l.value.trim().to_owned()),
        also: many("RDATE"),
        except: many("EXDATE"),
        instead_of: of("RECURRENCE-ID").and_then(time).map(|t| t.0),
        cancelled: of("STATUS").is_some_and(|l| l.value.trim().eq_ignore_ascii_case("CANCELLED")),
    })
}

/// "until" as the rule's reader wants it: in UTC.
fn with_until_in_utc(rule: &str, tz: Tz) -> String {
    let part = |p: &str| {
        let (key, value) = p.split_once('=')?;
        if !key.eq_ignore_ascii_case("UNTIL") {
            return None;
        }
        let (mut t, day) = moment(value, tz)?;
        if day {
            // The whole of the last day counts.
            t += TimeDelta::hours(24) - TimeDelta::seconds(1);
        }
        Some(format!("UNTIL={}", t.with_timezone(&Tz::UTC).format("%Y%m%dT%H%M%SZ")))
    };
    rule.split(';').map(|p| part(p).unwrap_or_else(|| p.to_owned())).collect::<Vec<_>>().join(";")
}

impl Event {
    /// Every start from `from` until before `to`. `moved`: those that
    /// another event took the place of.
    fn starts(&self, from: DateTime<Tz>, to: DateTime<Tz>, moved: &[DateTime<Tz>]) -> Vec<DateTime<Tz>> {
        let tz = self.start.timezone();
        let rule = self.rule.as_deref().and_then(|r| {
            let rule: RRule<Unvalidated> = with_until_in_utc(r, tz).parse().ok()?;
            rule.validate(self.start).ok()
        });
        let mut all = match rule {
            // One second wider: the library leaves out what is exactly on it.
            Some(rule) => {
                let second = TimeDelta::seconds(1);
                RRuleSet::new(self.start).rrule(rule).after(from - second).before(to + second).all(1000).dates
            }
            None => vec![self.start],
        };
        all.extend(&self.also);
        all.sort();
        all.dedup();
        all.retain(|t| *t >= from && *t < to && !self.except.contains(t) && !moved.contains(t));
        all
    }

    fn time(&self, start: DateTime<Tz>) -> Time {
        let (from, end) = (here(&start), here(&(start + self.lasts)));
        // Days are counted on the calendar: the clocks may change in between.
        let end = if self.days { from + TimeDelta::days(self.lasts.num_hours().saturating_add(12) / 24) } else { end };
        Time { start: from, end, days: self.days, title: self.title.clone(), place: self.place.clone() }
    }
}

impl Time {
    /// "Remind me at 17:00": a moment, not something that lasts.
    pub(crate) fn is_reminder(&self) -> bool {
        !self.days && self.start == self.end
    }

    /// "14:00-15:00 Dentist (Main St)" on this day.
    fn said(&self, day: NaiveDate) -> String {
        let (first, last) = (self.start.date() == day, self.end.date() == day);
        let hours = match (self.days, first, last) {
            (true, ..) | (false, false, false) => "all day".to_owned(),
            (false, true, true) if self.start == self.end => self.start.format("%H:%M").to_string(),
            (false, true, true) => format!("{}-{}", self.start.format("%H:%M"), self.end.format("%H:%M")),
            (false, true, false) => format!("from {}", self.start.format("%H:%M")),
            (false, false, true) => format!("until {}", self.end.format("%H:%M")),
        };
        let place = if self.place.is_empty() { String::new() } else { format!(" ({})", self.place) };
        format!("{hours} {}{place}", self.title)
    }

    fn is_on(&self, day: NaiveDate) -> bool {
        let starts = day.and_time(NaiveTime::MIN);
        let ends = starts + TimeDelta::days(1);
        self.start < ends && (self.end > starts || self.start >= starts)
    }
}

fn day_name(day: NaiveDate) -> String {
    day.format("%A %-d %B %Y (%Y-%m-%d)").to_string()
}

/// "2026-01-05", "today", "tomorrow" or "friday" (the next one, or today).
fn a_day(text: &str, today: NaiveDate) -> Result<NaiveDate> {
    let word = text.trim().to_lowercase();
    match word.as_str() {
        "today" => return Ok(today),
        "tomorrow" => return today.checked_add_days(Days::new(1)).context("too far"),
        _ => {}
    }
    if let Ok(weekday) = word.parse::<Weekday>() {
        let ahead = (7 + weekday.num_days_from_monday() - today.weekday().num_days_from_monday()) % 7;
        return today.checked_add_days(Days::new(ahead.into())).context("too far");
    }
    let day: NaiveDate =
        word.parse().ok().with_context(|| format!("write the day like 2026-01-31, today or friday, not {text:?}"))?;
    ensure!((1900..2200).contains(&day.year()), "the year {} is not in this calendar", day.year());
    Ok(day)
}

/// A day, or a day and an hour: "2026-01-05 14:00". Also "in 20 minutes",
/// and "14:00", the next time it is that late.
fn a_time(text: &str, now: NaiveDateTime) -> Result<(NaiveDate, Option<NaiveTime>)> {
    let today = now.date();
    let text = text.trim().replace('T', " ");
    if let Some(ahead) = text.strip_prefix("in ") {
        let (n, unit) = ahead.trim().split_once(' ').context("in how many minutes, hours or days?")?;
        let n: i64 = n.parse().ok().with_context(|| format!("in how many {unit}? {n:?} is no number"))?;
        let each = match unit.trim().trim_end_matches('s') {
            "second" | "sec" => TimeDelta::seconds(1),
            "minute" | "min" => TimeDelta::minutes(1),
            "hour" => TimeDelta::hours(1),
            "day" => TimeDelta::days(1),
            _ => bail!("in how many minutes, hours or days?"),
        };
        ensure!((1..=1000).contains(&n), "between 1 and 1000");
        let then = now + each * i32::try_from(n)?;
        return Ok((then.date(), Some(then.time())));
    }
    if let Some(hour) = an_hour(&text) {
        let next = Days::new(u64::from(hour <= now.time()));
        return Ok((today.checked_add_days(next).context("too far")?, Some(hour)));
    }
    let (day, hour) = match text.split_once(' ') {
        Some((day, hour)) => (day, Some(hour.trim())),
        None => (text.as_str(), None),
    };
    let hour = hour.map(|h| an_hour(h).with_context(|| format!("write the time like 14:30, not {h:?}"))).transpose()?;
    Ok((a_day(day, today)?, hour))
}

fn an_hour(text: &str) -> Option<NaiveTime> {
    ["%H:%M", "%H:%M:%S"].iter().find_map(|f| NaiveTime::parse_from_str(text, f).ok())
}

/// Homer sets timers and alarms as reminders called "Timer", "Timer: the
/// eggs" or "Alarm".
const TIMER: [&str; 2] = ["Timer", "Χρονόμετρο"];
const ALARM: [&str; 2] = ["Alarm", "Ξυπνητήρι"];

fn is_one_of(names: &[&str], title: &str) -> bool {
    let named = |t: &&str| title.strip_prefix(*t).is_some_and(|rest| rest.is_empty() || rest.starts_with(": "));
    names.iter().any(named)
}

/// These ring until they are stopped; other reminders are only shown.
pub(crate) fn rings(title: &str) -> bool {
    is_one_of(&TIMER, title) || is_one_of(&ALARM, title)
}

impl Calendar {
    pub fn new(home: &Path, data: &Path, trash: &Path) -> Result<Self> {
        let shelf = Shelf { dir: data.join("iliada/calendar"), ending: "ics" };
        Ok(Self { shelf, files: Files::new(home, trash)?, trash: trash.to_path_buf() })
    }

    /// When something was last added, changed or removed.
    pub(crate) fn changed(&self) -> Option<std::time::SystemTime> {
        self.shelf.dir.metadata().and_then(|m| m.modified()).ok()
    }

    pub(crate) fn between(&self, from: NaiveDate, to: NaiveDate) -> Vec<Time> {
        self.all().iter().flat_map(|(_, e)| Self::times(e, from, to)).collect()
    }

    pub fn run(&self, args: &[String]) -> Result<String> {
        self.run_at(args, Local::now().naive_local())
    }

    fn run_at(&self, args: &[String], now: NaiveDateTime) -> Result<String> {
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["show", from] => self.show(from, 7, now),
            ["show", from, days] => self.show(from, days.parse().context("how many days?")?, now),
            // For programs (iliada-assistant's lookups.rs): one day.
            ["json", day] => {
                let day = a_day(day, now.date())?;
                let next = day.succ_opt().context("too far")?;
                let mut times = self.between(day, next);
                times.sort_by(|a, b| (!a.days, a.start, &a.title).cmp(&(!b.days, b.start, &b.title)));
                let hour = |t: NaiveDateTime| (t.date() == day).then(|| t.format("%H:%M").to_string());
                let one = |t: &Time| {
                    let (from, to) = if t.days { (None, None) } else { (hour(t.start), hour(t.end)) };
                    serde_json::json!({ "from": from, "to": to, "title": t.title, "place": t.place })
                };
                Ok(serde_json::Value::from(times.iter().map(one).collect::<Vec<_>>()).to_string())
            }
            // For the Calendar window: the days that have something on.
            ["json-days", from, days] => {
                let from = a_day(from, now.date())?;
                self.days(from, days.parse().context("how many days?")?).map(|d| d.to_string())
            }
            ["remove-id", id] => {
                let all = self.all();
                let one = all.iter().find(|(path, _)| Shelf::id(path) == *id);
                let (path, events) = one.context("this event is not there any more")?;
                self.shelf.trash(path, &events[0].title, &self.trash)?;
                Ok(format!("{} is in the Trash.", events[0].title))
            }
            ["find", words] => self.find(words, now),
            ["add", title, when, more @ ..] => self.add(title, when, more, now),
            ["remind", title, when] => {
                let day = self.remind(title, when, now)?;
                Ok(format!("Reminder: {}, {}: {}.", day_name(day.date()), day.format("%H:%M"), title.trim()))
            }
            // For programs, as `iliada_bundle::day_and_time` writes it.
            ["json-remind", title, when] => {
                let at = self.remind(title, when, now)?.format("%A %Y-%m-%d %H:%M").to_string();
                Ok(serde_json::json!({ "title": title.trim(), "at": at }).to_string())
            }
            ["json-add", title, when] => {
                self.add(title, when, &[], now)?;
                let (day, hour) = a_time(when, now)?;
                let at = day.and_time(hour.unwrap_or(NaiveTime::MIN)).format("%A %Y-%m-%d %H:%M").to_string();
                Ok(serde_json::json!({ "title": title.trim(), "at": at, "whole_day": hour.is_none() }).to_string())
            }
            ["json-stop-timer"] | ["json-stop-alarm"] => {
                let names = if words[0] == "json-stop-alarm" { ALARM } else { TIMER };
                let stopped = self.stop(&names, now)?.map(|(title, at)| {
                    serde_json::json!({ "title": title, "at": at.format("%A %Y-%m-%d %H:%M").to_string() })
                });
                Ok(serde_json::json!(stopped).to_string())
            }
            // The timers and alarms to come; "left" is in seconds.
            ["json-ringing"] => {
                let mut all = self.ringing();
                all.retain(|(at, ..)| *at > now);
                all.sort_by_key(|(at, ..)| *at);
                let one = |(at, _, title): &(NaiveDateTime, PathBuf, String)| {
                    let left = (*at - now).num_seconds();
                    serde_json::json!({ "title": title, "at": at.format("%A %Y-%m-%d %H:%M").to_string(), "left": left })
                };
                Ok(serde_json::json!(all.iter().map(one).collect::<Vec<_>>()).to_string())
            }
            ["import", file] => self.import(file),
            ["remove", title] => self.remove(title, None, now),
            ["remove", title, day] => self.remove(title, Some(day), now),
            _ => bail!(
                "usage: iliada-control calendar show <day> [days] | find <words> | add <title> <day [hour]> [until=…] \
                 [place=…] [repeat=daily|weekly|monthly|yearly] | remind <title> <when> | import <file.ics> | remove <title> [day]"
            ),
        }
    }

    /// Each file with the events in it: one, or one that repeats and those
    /// that took the place of some of its times.
    fn all(&self) -> Vec<(PathBuf, Vec<Event>)> {
        let read = |text: &str| cards::blocks(text, "VEVENT").iter().filter_map(|(l, _)| event(l)).collect::<Vec<_>>();
        self.shelf.all().into_iter().map(|(p, t)| (p, read(&t))).filter(|(_, e)| !e.is_empty()).collect()
    }

    /// Every time in these days, in order.
    fn times(events: &[Event], from: NaiveDate, to: NaiveDate) -> Vec<Time> {
        let moved: Vec<_> = events.iter().filter_map(|e| e.instead_of).collect();
        let (first, last) = (at(Tz::LOCAL, from.and_time(NaiveTime::MIN)), at(Tz::LOCAL, to.and_time(NaiveTime::MIN)));
        let mut all: Vec<Time> = Vec::new();
        for e in events.iter().filter(|e| !e.cancelled) {
            let moved = if e.instead_of.is_some() { &[][..] } else { &moved };
            // What began before and is still on counts too.
            let starts = e.starts(first - e.lasts, last, moved);
            all.extend(starts.into_iter().map(|s| e.time(s)));
        }
        all.retain(|t| from.iter_days().take_while(|d| *d < to).any(|d| t.is_on(d)));
        all.sort_by(|a, b| (a.start, &a.title).cmp(&(b.start, &b.title)));
        all
    }

    /// Each day with its times: those of the whole day first. An hour is only
    /// there on the day it is on.
    fn days(&self, from: NaiveDate, days: u64) -> Result<serde_json::Value> {
        ensure!((1..=92).contains(&days), "between 1 and 92 days");
        let to = from.checked_add_days(Days::new(days)).context("too far")?;
        let mut times: Vec<(String, bool, Time)> = Vec::new();
        for (path, events) in self.all() {
            let repeats = events.iter().any(|e| e.rule.is_some());
            let id = Shelf::id(&path).to_owned();
            times.extend(Self::times(&events, from, to).into_iter().map(|t| (id.clone(), repeats, t)));
        }
        times.sort_by(|(_, _, a), (_, _, b)| (!a.days, a.start, &a.title).cmp(&(!b.days, b.start, &b.title)));
        let mut out = Vec::new();
        for day in from.iter_days().take_while(|d| *d < to) {
            let hour = |t: NaiveDateTime| (t.date() == day).then(|| t.format("%H:%M").to_string());
            let on = times.iter().filter(|(_, _, t)| t.is_on(day)).map(|(id, repeats, t)| {
                let (from, to) = if t.days { (None, None) } else { (hour(t.start), hour(t.end)) };
                serde_json::json!({
                    "id": id, "from": from, "to": to, "whole_day": t.days, "title": t.title, "place": t.place,
                    "repeats": repeats,
                })
            });
            let on: Vec<_> = on.collect();
            if !on.is_empty() {
                out.push(serde_json::json!({ "day": day.to_string(), "on": on }));
            }
        }
        Ok(out.into())
    }

    fn show(&self, from: &str, days: u64, now: NaiveDateTime) -> Result<String> {
        ensure!((1..=92).contains(&days), "between 1 and 92 days");
        let from = a_day(from, now.date())?;
        let to = from.checked_add_days(Days::new(days)).context("too far")?;
        let mut times = self.between(from, to);
        times.sort_by(|a, b| (!a.days, a.start, &a.title).cmp(&(!b.days, b.start, &b.title)));
        let mut by_day: BTreeMap<NaiveDate, Vec<String>> = BTreeMap::new();
        for day in from.iter_days().take_while(|d| *d < to) {
            let on: Vec<String> = times.iter().filter(|t| t.is_on(day)).map(|t| format!("  {}", t.said(day))).collect();
            if !on.is_empty() {
                by_day.insert(day, on);
            }
        }
        let mut out = vec![format!("Now it is {}, {}.", day_name(now.date()), now.format("%H:%M"))];
        let until = to.pred_opt().unwrap_or(to);
        if by_day.is_empty() {
            out.push(match self.shelf.all().is_empty() {
                true => "The calendar on this computer is empty. Events can be added one by one, or from an .ics \
                         file that another calendar exports."
                    .into(),
                false if days == 1 => format!("Nothing is on {}.", day_name(from)),
                false => format!("Nothing is on from {from} to {until}."),
            });
        }
        let mut left = EVENTS;
        for (day, on) in by_day {
            if left == 0 {
                out.push(format!("(more from {day}: ask for fewer days)"));
                break;
            }
            out.push(day_name(day));
            out.extend(on.iter().take(left).cloned());
            left = left.saturating_sub(on.len());
        }
        Ok(out.join("\n"))
    }

    fn find(&self, words: &str, now: NaiveDateTime) -> Result<String> {
        let words: Vec<String> = words.split_whitespace().map(fold).collect();
        ensure!(!words.is_empty(), "say a word of it");
        let today = now.date();
        let far = today.checked_add_days(Days::new(AHEAD)).context("too far")?;
        let mut next = Vec::new();
        let mut past = Vec::new();
        for (_, events) in self.all() {
            let fits = |title: &str, place: &str| {
                let all = fold(&format!("{title} {place}"));
                words.iter().all(|w| all.contains(w.as_str()))
            };
            if !events.iter().any(|e| fits(&e.title, &e.place)) {
                continue;
            }
            let repeats = events.iter().any(|e| e.rule.is_some());
            let coming = Self::times(&events, today, far).into_iter().find(|t| fits(&t.title, &t.place));
            if let Some(t) = coming {
                next.push((t, repeats));
            } else if let Some(e) = events.iter().find(|e| !e.cancelled && fits(&e.title, &e.place)) {
                past.push((e.time(e.start), repeats));
            }
        }
        next.sort_by_key(|(t, _)| t.start);
        past.sort_by_key(|(t, _)| std::cmp::Reverse(t.start));
        let line = |(t, repeats): &(Time, bool), was: bool| {
            let day = t.start.date();
            let more = match (was, repeats) {
                (false, true) => ", and again after",
                (true, true) => " (the first time; it has ended)",
                (true, false) => " (past)",
                (false, false) => "",
            };
            format!("{}: {}{more}", day_name(day), t.said(day))
        };
        let lines = next.iter().map(|t| line(t, false)).chain(past.iter().map(|t| line(t, true)));
        let out: Vec<String> = lines.take(EVENTS / 2).collect();
        Ok(if out.is_empty() { "Nothing in the calendar has these words.".into() } else { out.join("\n") })
    }

    fn add(&self, title: &str, when: &str, more: &[&str], now: NaiveDateTime) -> Result<String> {
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        ensure!(!title.is_empty(), "an event needs a title");
        let (day, hour) = a_time(when, now)?;
        let (mut until, mut place, mut rule) = (None, String::new(), String::new());
        for d in more {
            let (key, value) = d.split_once('=').with_context(|| format!("{d:?}: write it as name=value"))?;
            match key {
                _ if value.trim().is_empty() => {}
                // "15:00" is on the same day, or past midnight.
                "until" => {
                    until = Some(match (an_hour(value.trim()), hour) {
                        (Some(h), Some(from)) => {
                            let next = Days::new(u64::from(h <= from));
                            (day.checked_add_days(next).context("too far")?, Some(h))
                        }
                        (Some(_), None) => bail!("it has an end but no hour to start"),
                        (None, _) => a_time(value, now)?,
                    });
                }
                "place" => place = format!("LOCATION:{}\n", cards::escaped(value)),
                "repeat" => {
                    ensure!(
                        matches!(value, "daily" | "weekly" | "monthly" | "yearly"),
                        "it can repeat daily, weekly, monthly or yearly"
                    );
                    rule = format!("RRULE:FREQ={}\n", value.to_uppercase());
                }
                _ => bail!("an event has no {key:?}"),
            }
        }
        let times = match (hour, until) {
            (Some(h), until) => {
                let start = day.and_time(h);
                let end = match until {
                    Some((d, Some(h))) => d.and_time(h),
                    Some((_, None)) => bail!("say at what time it ends"),
                    None => start + TimeDelta::hours(1),
                };
                ensure!(end > start, "it ends before it starts");
                let form = "%Y%m%dT%H%M%S";
                format!("DTSTART:{}\nDTEND:{}\n", start.format(form), end.format(form))
            }
            (None, until) => {
                let last = until.map_or(day, |u| u.0);
                ensure!(last >= day, "it ends before it starts");
                // The end is the day after the last one.
                let end = last.checked_add_days(Days::new(1)).context("too far")?;
                format!("DTSTART;VALUE=DATE:{}\nDTEND;VALUE=DATE:{}\n", day.format("%Y%m%d"), end.format("%Y%m%d"))
            }
        };
        let id = cards::new_id()?;
        let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
        let title = cards::escaped(&title);
        let body =
            format!("BEGIN:VEVENT\nUID:{id}\nDTSTAMP:{stamp}\n{times}SUMMARY:{title}\n{place}{rule}END:VEVENT\n");
        let (lines, _) = cards::blocks(&body, "VEVENT").into_iter().next().context("this event cannot be written")?;
        let made = event(&lines).context("this event cannot be written")?;
        self.shelf.put(&self.shelf.path(&id), &file_of(&body))?;
        let again = if rule.is_empty() { "" } else { ", and again after" };
        Ok(format!("Added: {}: {}{again}.", day_name(day), made.time(made.start).said(day)))
    }

    /// Something to be told of at a moment. Without an hour: at nine.
    fn remind(&self, title: &str, when: &str, now: NaiveDateTime) -> Result<NaiveDateTime> {
        ensure!(!title.trim().is_empty(), "remind of what?");
        let (day, hour) = a_time(when, now)?;
        let at = day.and_time(hour.or_else(|| NaiveTime::from_hms_opt(9, 0, 0)).unwrap_or_default());
        ensure!(at > now, "{} has passed", at.format("%Y-%m-%d %H:%M"));
        let id = cards::new_id()?;
        let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
        // No end: it does not last (RFC 5545, 3.6.1).
        let body = format!(
            "BEGIN:VEVENT\nUID:{id}\nDTSTAMP:{stamp}\nDTSTART:{}\nSUMMARY:{}\nEND:VEVENT\n",
            at.format("%Y%m%dT%H%M%S"),
            cards::escaped(title)
        );
        self.shelf.put(&self.shelf.path(&id), &file_of(&body))?;
        Ok(at)
    }

    /// The timers and alarms, over or not: when, the file and the title.
    pub(crate) fn ringing(&self) -> Vec<(NaiveDateTime, PathBuf, String)> {
        let one = |(path, events): (PathBuf, Vec<Event>)| {
            let [event] = events.as_slice() else { return None };
            let timer = rings(&event.title) && event.rule.is_none() && event.time(event.start).is_reminder();
            timer.then(|| (here(&event.start), path, event.title.clone()))
        };
        self.all().into_iter().filter_map(one).collect()
    }

    /// What rings now is deleted, whatever it is called (its ringing ends
    /// with it), or else the next one with such a name. Not to the Trash:
    /// nobody wants an old timer back.
    fn stop(&self, names: &[&str], now: NaiveDateTime) -> Result<Option<(String, NaiveDateTime)>> {
        let all = self.ringing().into_iter().filter(|(at, _, title)| *at <= now || is_one_of(names, title));
        let next = all.min_by_key(|(at, ..)| *at);
        let Some((at, path, title)) = next else { return Ok(None) };
        std::fs::remove_file(path)?;
        Ok(Some((title, at)))
    }

    /// What rang does not stay in the calendar.
    pub(crate) fn clear_rung(&self, now: NaiveDateTime) {
        for (_, path, _) in self.ringing().into_iter().filter(|(at, ..)| *at <= now) {
            let _ = std::fs::remove_file(path);
        }
    }

    fn import(&self, file: &str) -> Result<String> {
        let text = self.files.text(file)?;
        let mut events: BTreeMap<String, String> = BTreeMap::new();
        let mut unread = 0;
        for (lines, whole) in cards::blocks(&text, "VEVENT") {
            if event(&lines).is_none() {
                unread += 1;
                continue;
            }
            let uid = lines.iter().find(|l| l.name == "UID").map_or(whole.clone(), |l| l.value.trim().to_owned());
            events.entry(uid).or_default().push_str(&whole);
        }
        ensure!(!events.is_empty(), "there are no events in {file}: it takes an .ics file");
        for (uid, body) in &events {
            self.shelf.put_many(&self.shelf.path(uid), &file_of(body))?;
        }
        let left = if unread > 0 { format!(" {unread} had no day and were left out.") } else { String::new() };
        Ok(format!("{} events from {file} are in the calendar now.{left}", events.len()))
    }

    fn remove(&self, title: &str, day: Option<&str>, now: NaiveDateTime) -> Result<String> {
        let day = day.map(|d| a_day(d, now.date())).transpose()?;
        let all = self.all();
        let same: Vec<_> = all
            .iter()
            .filter(|(_, events)| {
                events.iter().any(|e| fold(&e.title) == fold(title.trim()))
                    && day.is_none_or(|d| !Self::times(events, d, d.succ_opt().unwrap_or(d)).is_empty())
            })
            .collect();
        match same.as_slice() {
            [] => bail!(
                "nothing in the calendar is called {title}{}",
                day.map(|d| format!(" on {d}")).unwrap_or_default()
            ),
            [(path, events)] => {
                self.shelf.trash(path, &events[0].title, &self.trash)?;
                let all = if events.iter().any(|e| e.rule.is_some()) { ", with every time it repeats" } else { "" };
                Ok(format!("{} is in the Trash{all}.", events[0].title))
            }
            many => bail!("{} events are called {title}: say which day", many.len()),
        }
    }
}

fn file_of(events: &str) -> String {
    format!("BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Iliada//Calendar//EN\n{events}END:VCALENDAR\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(tempfile::TempDir, Calendar);

    fn home() -> Home {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join(".local/share");
        let c = Calendar::new(t.path(), &data, &data.join("Trash")).unwrap();
        Home(t, c)
    }

    impl Home {
        /// On Monday 5 January 2026 at 10:00.
        fn go(&self, args: &[&str]) -> Result<String> {
            let now = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap().and_hms_opt(10, 0, 0).unwrap();
            self.1.run_at(&args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>(), now)
        }
        /// Without the line that says what time it is.
        fn on(&self, day: &str, days: &str) -> Vec<String> {
            self.go(&["show", day, days]).unwrap().lines().skip(1).map(str::to_owned).collect()
        }
        fn import(&self, events: &str) {
            std::fs::write(self.0.path().join("c.ics"), format!("BEGIN:VCALENDAR\r\n{events}END:VCALENDAR\r\n"))
                .unwrap();
            self.go(&["import", "c.ics"]).unwrap();
        }
    }

    #[test]
    fn the_window_gets_each_day_and_removes_the_one_it_shows() {
        let h = home();
        h.go(&["add", "Party", "2026-01-06 22:00", "until=02:00"]).unwrap();
        h.go(&["add", "Gym", "2026-01-06 18:00", "repeat=weekly"]).unwrap();
        h.go(&["add", "Gym", "2026-01-07"]).unwrap();
        let days = || -> serde_json::Value {
            serde_json::from_str(&h.go(&["json-days", "2026-01-05", "14"]).unwrap()).unwrap()
        };
        let said = |v: &serde_json::Value| -> Vec<String> {
            let on = |d: &serde_json::Value| {
                let one = |e: &serde_json::Value| {
                    let hour = |k: &str| e[k].as_str().unwrap_or("-").to_owned();
                    format!("{} {} {} {}", d["day"].as_str().unwrap(), hour("from"), hour("to"), hour("title"))
                };
                d["on"].as_array().unwrap().iter().map(one).collect::<Vec<_>>()
            };
            v.as_array().unwrap().iter().flat_map(on).collect()
        };
        let all = days();
        assert_eq!(
            said(&all),
            [
                "2026-01-06 18:00 19:00 Gym",
                "2026-01-06 22:00 - Party",
                "2026-01-07 - - Gym",
                "2026-01-07 - 02:00 Party",
                "2026-01-13 18:00 19:00 Gym",
            ]
        );
        let (weekly, once) = (&all[0]["on"][0], &all[1]["on"][0]);
        assert!(weekly["repeats"] == true && once["repeats"] == false && once["whole_day"] == true);
        h.go(&["remove-id", weekly["id"].as_str().unwrap()]).unwrap();
        assert_eq!(said(&days()), ["2026-01-06 22:00 - Party", "2026-01-07 - - Gym", "2026-01-07 - 02:00 Party"]);
        assert!(h.go(&["remove-id", "../x"]).is_err());
        assert!(h.go(&["json-days", "today", "0"]).is_err());
    }

    #[test]
    fn an_event_is_added_seen_and_removed() {
        let h = home();
        assert!(h.go(&["show", "today"]).unwrap().contains("is empty"));
        let said = h.go(&["add", "Οδοντίατρος", "tomorrow 14:00", "until=15:30", "place=Main St 5, Athens"]).unwrap();
        assert_eq!(said, "Added: Tuesday 6 January 2026 (2026-01-06): 14:00-15:30 Οδοντίατρος (Main St 5, Athens).");
        // At the same time: by title, whichever was written first.
        h.go(&["add", "Trip", "2026-01-06", "until=2026-01-08"]).unwrap();
        for more in ["Name day", "B", "A"] {
            h.go(&["add", more, "tuesday"]).unwrap();
        }
        let day = "Tuesday 6 January 2026 (2026-01-06)";
        let all = [
            day,
            "  all day A",
            "  all day B",
            "  all day Name day",
            "  all day Trip",
            "  14:00-15:30 Οδοντίατρος (Main St 5, Athens)",
        ];
        assert_eq!(h.on("tomorrow", "1"), all);
        assert_eq!(h.on("2026-01-08", "1").len(), 2, "the last day of the trip");
        assert_eq!(h.on("2026-01-09", "1"), ["Nothing is on Friday 9 January 2026 (2026-01-09)."]);
        assert!(h.go(&["find", "οδοντιατρος"]).unwrap().starts_with(day));
        let json: serde_json::Value = serde_json::from_str(&h.go(&["json", "tuesday"]).unwrap()).unwrap();
        assert_eq!(json[0], serde_json::json!({ "from": null, "to": null, "title": "A", "place": "" }));
        assert_eq!((&json[4]["from"], &json[4]["to"]), (&"14:00".into(), &"15:30".into()));
        h.go(&["remove", "οδοντιατρος"]).unwrap();
        assert_eq!(h.on("tomorrow", "1").len(), 5);
        assert!(h.0.path().join(".local/share/Trash/files/Οδοντίατρος.ics").exists());
        assert!(h.go(&["remove", "Name"]).is_err(), "only by the whole title");
    }

    #[test]
    fn what_makes_no_sense_is_not_written() {
        let h = home();
        for bad in [
            vec!["add", "", "today"],
            vec!["add", "x", "someday"],
            vec!["add", "x", "2026-02-30"],
            vec!["add", "x", "9999999-01-01"],
            vec!["add", "x", "today 25:00"],
            vec!["add", "x", "today", "until=15:00"],
            vec!["add", "x", "today 14:00", "until=2026-01-04 10:00"],
            vec!["add", "x", "today", "until=2026-01-04"],
            vec!["add", "x", "today", "repeat=hourly"],
            vec!["add", "x", "today", "colour=red"],
            vec!["show", "today", "0"],
            vec!["show", "today", "4000"],
        ] {
            assert!(h.go(&bad).is_err(), "{bad:?}");
        }
        assert!(h.1.all().is_empty());
        // Past midnight is the next day.
        h.go(&["add", "Party", "today 22:00", "until=02:00"]).unwrap();
        let days = h.on("today", "2");
        assert_eq!((days[1].as_str(), days[3].as_str()), ("  from 22:00 Party", "  until 02:00 Party"));
        // A title is only a title.
        h.go(&["add", "a\nEND:VEVENT\nBEGIN:VEVENT", "today 9:00"]).unwrap();
        assert_eq!(h.1.all().iter().map(|(_, e)| e.len()).sum::<usize>(), 2);
    }

    #[test]
    fn a_reminder_is_a_moment() {
        let h = home();
        let said = h.go(&["remind", "Call mum, please", "in 20 minutes"]).unwrap();
        assert_eq!(said, "Reminder: Monday 5 January 2026 (2026-01-05), 10:20: Call mum, please.");
        let now = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap().and_hms_opt(10, 0, 7).unwrap();
        let soon = home().1.remind("Tea", "in 40 seconds", now).unwrap();
        assert_eq!(soon, now + TimeDelta::seconds(40), "to the second");
        assert!(h.go(&["remind", "Milk", "09:30"]).unwrap().contains("6 January"), "half past nine has been");
        assert!(h.go(&["remind", "Bread", "11:00"]).unwrap().contains("5 January"));
        assert!(h.go(&["json-remind", "Rent", "friday"]).unwrap().contains("Friday 2026-01-09 09:00"));
        assert_eq!(h.on("today", "1")[1..], ["  10:20 Call mum, please", "  11:00 Bread"]);
        assert!(h.1.all().iter().all(|(_, e)| e[0].time(e[0].start).is_reminder()));
        for (title, when) in
            [("", "11:00"), ("x", "today 8:00"), ("x", "in a while"), ("x", "in 0 minutes"), ("x", "in 5 moons")]
        {
            assert!(h.go(&["remind", title, when]).is_err(), "{title} {when}");
        }
    }

    #[test]
    fn an_event_is_added_for_programs() {
        let h = home();
        let said: serde_json::Value =
            serde_json::from_str(&h.go(&["json-add", "Dentist", "tomorrow 09:00"]).unwrap()).unwrap();
        assert_eq!(said["title"], "Dentist");
        assert!(said["at"].as_str().unwrap().ends_with(" 09:00"), "{said}");
        assert_eq!(said["whole_day"], false);
        assert!(h.go(&["json-add", "Holiday", "friday"]).unwrap().contains("\"whole_day\":true"));
        assert!(h.go(&["json", "tomorrow"]).unwrap().contains("Dentist"));
        assert!(h.go(&["json-add", "Dentist", "some day"]).is_err());
    }

    #[test]
    fn the_timer_that_ends_next_is_stopped() {
        let h = home();
        assert_eq!(h.go(&["json-stop-timer"]).unwrap(), "null");
        h.go(&["remind", "Timer: the eggs", "in 20 minutes"]).unwrap();
        h.go(&["remind", "Timer", "in 5 minutes"]).unwrap();
        h.go(&["remind", "Timers for the kitchen", "in 2 minutes"]).unwrap();
        h.go(&["add", "Timer", "2026-01-05 08:00"]).unwrap();
        assert!(h.go(&["json-stop-timer"]).unwrap().contains("10:05"));
        assert!(h.go(&["json-stop-timer"]).unwrap().contains("Timer: the eggs"));
        assert_eq!(h.go(&["json-stop-timer"]).unwrap(), "null", "what is left is no timer, or over");
        assert_eq!(h.on("today", "1").len(), 3);
        assert!(!h.0.path().join(".local/share/Trash").exists(), "a timer is no use in the Trash");
    }

    #[test]
    fn an_alarm_is_stopped_by_its_name_and_what_rings_by_any() {
        let h = home();
        h.go(&["remind", "Timer", "in 5 minutes"]).unwrap();
        h.go(&["remind", "Alarm", "in 20 minutes"]).unwrap();
        assert!(h.go(&["json-stop-alarm"]).unwrap().contains("\"Alarm\""), "not the timer, which is sooner");
        assert_eq!(h.go(&["json-stop-alarm"]).unwrap(), "null");
        let ringing = h.go(&["json-ringing"]).unwrap();
        assert!(
            ringing.contains("\"left\":300") && ringing.contains("10:05") && !ringing.contains("Alarm"),
            "{ringing}"
        );
        let at = h.1.ringing()[0].0;
        let (title, _) = h.1.stop(&ALARM, at).unwrap().unwrap();
        assert_eq!(title, "Timer", "it rings: \"stop the alarm\" means it");
        assert!(rings("Ξυπνητήρι") && !rings("Alarming news"));
    }

    #[test]
    fn a_timer_that_rang_leaves_the_calendar() {
        let h = home();
        for (title, when) in
            [("Timer", "in 5 minutes"), ("Timer: the eggs", "in 20 minutes"), ("Bread", "in 5 minutes")]
        {
            h.go(&["remind", title, when]).unwrap();
        }
        let now = h.1.ringing().iter().map(|(at, ..)| *at).min().unwrap();
        h.1.clear_rung(now);
        let left = h.on("today", "1").join("\n");
        assert!(left.contains("the eggs") && left.contains("Bread") && !left.contains("10:05 Timer"), "{left}");
    }

    #[test]
    fn what_repeats_is_there_each_time() {
        let h = home();
        h.go(&["add", "Gym", "2026-01-05 18:00", "repeat=weekly"]).unwrap();
        h.go(&["add", "Birthday", "2020-01-19", "repeat=yearly"]).unwrap();
        let all = h.on("today", "21");
        assert_eq!(all.iter().filter(|l| l.contains("18:00-19:00 Gym")).count(), 3, "{all:?}");
        assert!(all.contains(&"  all day Birthday".to_owned()), "{all:?}");
        assert!(h.go(&["find", "birthday"]).unwrap().contains("2026-01-19): all day Birthday, and again after"));
        // Through the summer clock change it stays at 18:00.
        assert!(h.on("2026-07-06", "1").contains(&"  18:00-19:00 Gym".to_owned()));
        assert!(h.go(&["remove", "gym"]).unwrap().contains("every time"));
    }

    /// As Google and Outlook write them.
    #[test]
    fn another_calendars_events_come_in_once() {
        let h = home();
        let week = "BEGIN:VEVENT\r\nUID:w\r\nDTSTART;TZID=Europe/Athens:20260105T120000\r\n\
                    DTEND;TZID=Europe/Athens:20260105T130000\r\nRRULE:FREQ=WEEKLY;UNTIL=20260126T235959;BYDAY=MO\r\n\
                    EXDATE;TZID=Europe/Athens:20260112T120000\r\nSUMMARY:Team\\, weekly\r\n\
                    BEGIN:VALARM\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\nEND:VEVENT\r\n\
                    BEGIN:VEVENT\r\nUID:w\r\nRECURRENCE-ID;TZID=Europe/Athens:20260119T120000\r\n\
                    DTSTART;TZID=Europe/Athens:20260120T120000\r\nDURATION:PT30M\r\nSUMMARY:Team\\, moved\r\nEND:VEVENT\r\n\
                    BEGIN:VEVENT\r\nUID:gone\r\nDTSTART:20260106T100000Z\r\nSTATUS:CANCELLED\r\nSUMMARY:Off\r\nEND:VEVENT\r\n\
                    BEGIN:VEVENT\r\nUID:o\r\nDTSTART;TZID=GTB Standard Time:20260107T090000\r\nSUMMARY:Outlook\r\nEND:VEVENT\r\n\
                    BEGIN:VEVENT\r\nUID:bad\r\nSUMMARY:No day\r\nEND:VEVENT\r\n";
        for _ in 0..2 {
            h.import(week);
            let all = h.on("2026-01-01", "60");
            let is = |what: &str| all.iter().filter(|l| l.contains(what)).count();
            assert_eq!((is("Team, weekly"), is("Team, moved"), is("Off")), (2, 1, 0), "{all:?}");
            assert_eq!(is("09:00 Outlook"), 1, "{all:?}");
        }
        let there = |d, h| Tz::Europe__Athens.with_ymd_and_hms(2026, 1, d, h, 0, 0).unwrap();
        let (_, events) = h.1.all().into_iter().find(|(_, e)| e.len() == 2).unwrap();
        let from = at(Tz::LOCAL, NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_time(NaiveTime::MIN));
        let starts = events[0].starts(from, from + TimeDelta::days(60), &[there(19, 12)]);
        assert_eq!(starts, [there(5, 12), there(26, 12)]);
        assert!(h.go(&["import", "none.ics"]).is_err());
    }

    #[test]
    fn a_rule_ends_on_its_last_day() {
        let h = home();
        h.import(
            "BEGIN:VEVENT\r\nUID:a\r\nDTSTART;VALUE=DATE:20260105\r\nRRULE:FREQ=DAILY;UNTIL=20260107\r\nSUMMARY:Fair\r\nEND:VEVENT\r\n",
        );
        assert_eq!(h.on("today", "9").iter().filter(|l| l.contains("all day Fair")).count(), 3);
        assert!(h.go(&["remove", "Fair", "2026-01-20"]).is_err());
        h.go(&["remove", "Fair", "2026-01-07"]).unwrap();
    }

    #[test]
    fn lengths_are_read() {
        assert_eq!(duration("PT1H30M"), Some(TimeDelta::minutes(90)));
        assert_eq!(duration("P1W"), Some(TimeDelta::days(7)));
        assert_eq!(duration("P1DT2H"), Some(TimeDelta::hours(26)));
        assert_eq!(duration("1H"), None);
        assert_eq!(duration("PT99999999999999999H"), None);
    }
}
