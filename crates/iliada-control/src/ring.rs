//! Alarms and timers ring until they are stopped: with a click on the
//! banner, by closing it, or by telling Homer. And they wake a computer that
//! sleeps.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use chrono::NaiveDateTime;

/// Nobody is there: the noise ends, and an ordinary notice says what rang.
pub(crate) const LONGEST: Duration = Duration::from_secs(10 * 60);
const PAUSE: Duration = Duration::from_millis(700);
const STEP: Duration = Duration::from_millis(100);
/// A banner gone sooner than a person can close it was never on the screen.
const SEEN: Duration = Duration::from_millis(700);

const UNIT: &str = "iliada-alarm";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ended {
    /// The banner was clicked or closed.
    Closed,
    /// Something keeps it off the screen.
    NotShown,
    /// Stopped from elsewhere.
    Stopped,
    TooLong,
}

fn quiet(command: &mut Command) -> std::io::Result<Child> {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
}

fn end(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Plays `sound` again and again for as long as `banner` runs, at most
/// `longest`, and until `stopped`.
fn until_closed(
    banner: &mut Command,
    sound: &mut Command,
    stopped: &dyn Fn() -> bool,
    longest: Duration,
) -> std::io::Result<Ended> {
    let began = Instant::now();
    let mut banner = quiet(banner)?;
    let mut playing: Option<Child> = None;
    let mut next = began;
    let ended = loop {
        if !matches!(banner.try_wait(), Ok(None)) {
            break if began.elapsed() < SEEN { Ended::NotShown } else { Ended::Closed };
        }
        if stopped() {
            break Ended::Stopped;
        }
        if began.elapsed() >= longest {
            break Ended::TooLong;
        }
        if playing.as_mut().is_some_and(|p| !matches!(p.try_wait(), Ok(None))) {
            playing = None;
            next = Instant::now() + PAUSE;
        }
        // Not before it is known that there is a banner to stop it with.
        if playing.is_none() && Instant::now() >= next && began.elapsed() >= SEEN {
            playing = quiet(sound).ok();
        }
        std::thread::sleep(STEP);
    };
    if let Some(p) = playing {
        end(p);
    }
    if matches!(ended, Ended::Stopped | Ended::TooLong) {
        // Told so, notify-send takes its banner off the screen: there is
        // nothing to stop any more.
        let _ = quiet(Command::new("kill").args(["-INT", &banner.id().to_string()])).and_then(|mut k| k.wait());
        std::thread::sleep(STEP * 5);
    }
    end(banner);
    Ok(ended)
}

fn alarm_sound() -> Option<PathBuf> {
    let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let of = |dir: &str| Path::new(dir).join("sounds/freedesktop/stereo/alarm-clock-elapsed.oga");
    dirs.split(':').chain(["/run/current-system/sw/share"]).map(of).find(|p| p.is_file())
}

fn how_to_stop(text: &str, el: bool) -> String {
    format!("{text}\n{}", if el { "Κάντε κλικ για να σταματήσει." } else { "Click to stop." })
}

/// Until it is stopped, or `file` (its place in the calendar) is gone.
pub(crate) fn ring(title: &str, text: &str, el: bool, file: &Path) -> std::io::Result<Ended> {
    let mut banner = Command::new("notify-send");
    banner.args(["--app-name=Calendar", "--icon=org.iliada.Calendar", "--expire-time", "0", "--wait"]);
    // Transient: once stopped, it is nothing to read later.
    banner.args(["--transient", "--urgency=critical", "--hint=boolean:suppress-sound:true"]);
    // Shown whatever Do Not Disturb and the Calendar's switches say.
    banner.arg("--hint=boolean:x-iliada-alarm:true");
    // COSMIC's banners show no buttons: "default" is a click anywhere on it.
    banner.arg(if el { "--action=default=Διακοπή" } else { "--action=default=Stop" });
    banner.args(["--", title, &how_to_stop(text, el)]);
    let mut sound = Command::new("pw-play");
    sound.args(alarm_sound());
    until_closed(&mut banner, &mut sound, &|| !file.exists(), LONGEST)
}

/// What systemd is told, to wake the computer at `at`.
fn waking(at: NaiveDateTime) -> Vec<String> {
    let when = format!("--on-calendar={}", at.format("%Y-%m-%d %H:%M:%S"));
    let unit = format!("--unit={UNIT}");
    let more = ["--timer-property=WakeSystem=yes", "--timer-property=AccuracySec=1s", "true"];
    ["--user", "--quiet", "--collect", &unit, &when].into_iter().chain(more).map(str::to_owned).collect()
}

/// The computer wakes for the next one that rings, and for no other.
pub(crate) fn wake_at(next: Option<NaiveDateTime>) {
    let timer = format!("{UNIT}.timer");
    let _ = quiet(Command::new("systemctl").args(["--user", "stop", &timer])).and_then(|mut c| c.wait());
    let Some(at) = next else { return };
    let set = quiet(Command::new("systemd-run").args(waking(at))).and_then(|mut c| c.wait());
    if !set.is_ok_and(|s| s.success()) {
        tracing::warn!("the computer will not wake up for an alarm");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        let mut c = Command::new("sh");
        c.args(["-c", script]);
        c
    }

    #[test]
    fn it_rings_again_and_again_until_the_banner_is_closed() {
        let t = tempfile::tempdir().unwrap();
        let rang = t.path().join("rang");
        let mut sound = sh(&format!("echo x >> '{}'", rang.display()));
        let ended = until_closed(&mut sh("exec sleep 4"), &mut sound, &|| false, LONGEST).unwrap();
        assert_eq!(ended, Ended::Closed);
        let times = std::fs::read_to_string(&rang).unwrap().lines().count();
        assert!(times >= 2, "{times}");
        std::thread::sleep(PAUSE * 2);
        assert_eq!(std::fs::read_to_string(&rang).unwrap().lines().count(), times, "silent after that");
    }

    #[test]
    fn it_ends_when_told_or_when_nobody_comes() {
        let began = Instant::now();
        let long = || sh("exec sleep 30");
        let told = || began.elapsed() > Duration::from_secs(1);
        assert_eq!(until_closed(&mut long(), &mut long(), &told, LONGEST).unwrap(), Ended::Stopped);
        let short = Duration::from_secs(1);
        assert_eq!(until_closed(&mut long(), &mut long(), &|| false, short).unwrap(), Ended::TooLong);
        assert!(began.elapsed() < Duration::from_secs(15), "the sound ends too");
    }

    #[test]
    fn a_banner_that_says_how_to_stop_it_goes_when_the_noise_does() {
        let t = tempfile::tempdir().unwrap();
        let gone = t.path().join("gone");
        let mut banner = sh(&format!("trap 'touch \"{}\"; exit' INT; while :; do sleep 0.1; done", gone.display()));
        let ended = until_closed(&mut banner, &mut sh("true"), &|| false, Duration::from_secs(1)).unwrap();
        assert_eq!(ended, Ended::TooLong);
        assert!(gone.exists(), "it was not told to go");
    }

    #[test]
    fn without_a_banner_there_is_no_noise() {
        let t = tempfile::tempdir().unwrap();
        let rang = t.path().join("rang");
        let mut sound = sh(&format!("echo x >> '{}'", rang.display()));
        assert_eq!(until_closed(&mut sh("true"), &mut sound, &|| false, LONGEST).unwrap(), Ended::NotShown);
        assert!(!rang.exists());
    }

    #[test]
    fn the_banner_says_how_it_is_stopped() {
        assert_eq!(how_to_stop("7:00 AM", false), "7:00 AM\nClick to stop.");
        assert!(how_to_stop("07:00", true).ends_with("σταματήσει."));
    }

    #[test]
    fn the_computer_is_woken_at_the_minute() {
        let at = NaiveDateTime::parse_from_str("2026-01-06 07:00", "%Y-%m-%d %H:%M").unwrap();
        let args = waking(at);
        assert!(args.contains(&"--on-calendar=2026-01-06 07:00:00".to_owned()), "{args:?}");
        assert!(args.contains(&"--timer-property=WakeSystem=yes".to_owned()), "{args:?}");
    }
}
