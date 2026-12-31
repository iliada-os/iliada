//! The time as the person's clock writes it: "17:00" or "5:00 PM". The choice
//! is made in Settings, Date & time; the clock in the top bar, Calendar,
//! reminders, Do Not Disturb and Homer all keep to it.

use std::path::PathBuf;

/// Places that write the time with AM and PM. nix/modules/language.nix reads
/// the same list for the top bar, the lock screen and Settings.
const TWELVE_HOUR: &str = include_str!("twelve-hour.txt");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hours {
    pub hours_24: bool,
    /// The words are Greek: "μ.μ.", not "PM".
    pub el: bool,
}

impl Hours {
    /// As chosen on this computer, in Greek or not.
    pub fn chosen(el: bool) -> Self {
        let chosen = config().and_then(|f| std::fs::read_to_string(f).ok());
        Self { hours_24: chosen.and_then(|t| t.trim().parse().ok()).unwrap_or_else(|| in_24(&locale("LC_TIME"))), el }
    }

    /// As chosen on this computer, in its language.
    pub fn of_the_computer() -> Self {
        Self::chosen(locale("LC_MESSAGES").starts_with("el"))
    }

    /// "17:00" as it is written here. What is no hour stays as it is.
    pub fn write(self, time: &str) -> String {
        let hour = time.split_once(':').and_then(|(h, m)| Some((h.parse::<u32>().ok().filter(|h| *h < 24)?, m)));
        let Some((hour, minutes)) = hour.filter(|_| !self.hours_24) else { return time.to_owned() };
        let half = match (hour < 12, self.el) {
            (true, false) => "AM",
            (false, false) => "PM",
            (true, true) => "π.μ.",
            (false, true) => "μ.μ.",
        };
        format!("{}:{minutes} {half}", (hour + 11) % 12 + 1)
    }
}

/// Where Settings keeps the choice.
fn config() -> Option<PathBuf> {
    let home = || std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"));
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(home)?;
    Some(base.join("cosmic/com.system76.CosmicAppletTime/v1/military_time"))
}

fn locale(what: &str) -> String {
    let set = |v: &str| std::env::var(v).ok().filter(|l| !l.is_empty());
    ["LC_ALL", what, "LANG"].iter().find_map(|v| set(v)).unwrap_or_default()
}

/// Whether the clock counts 24 hours before anyone chose.
pub fn by_place() -> bool {
    in_24(&locale("LC_TIME"))
}

fn in_24(locale: &str) -> bool {
    let place = locale.split('.').next().and_then(|l| l.split_once('_')).map_or("", |(_, place)| place);
    !TWELVE_HOUR.split_whitespace().any(|p| p == place)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_as_the_clock_writes_it() {
        let en = Hours { hours_24: false, el: false };
        for (time, said) in [
            ("00:05", "12:05 AM"),
            ("09:00", "9:00 AM"),
            ("12:00", "12:00 PM"),
            ("17:30", "5:30 PM"),
            ("23:59", "11:59 PM"),
        ] {
            assert_eq!(en.write(time), said);
            assert_eq!(Hours { hours_24: true, ..en }.write(time), time);
        }
        assert_eq!(Hours { el: true, ..en }.write("17:00"), "5:00 μ.μ.");
        assert_eq!(Hours { el: true, ..en }.write("07:00"), "7:00 π.μ.");
        for no_hour in ["", "soon", "25:00"] {
            assert_eq!(en.write(no_hour), no_hour);
        }
    }

    #[test]
    fn the_place_decides_until_someone_chooses() {
        assert!(!in_24("en_US.UTF-8"));
        assert!(in_24("el_GR.UTF-8") && in_24("en_GB.UTF-8"));
        assert!(in_24("C.UTF-8") && in_24(""));
    }
}
