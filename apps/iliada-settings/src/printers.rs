//! Settings → Printers: the printers of this computer and the ones near it,
//! through the commands of CUPS (`lpstat`, `lpinfo`, `lpadmin`). An
//! administrator may use them without a password.

use std::process::Stdio;
use std::time::Duration;

/// A printer this computer can print on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Printer {
    /// What CUPS calls it: no spaces.
    pub id: String,
    /// What people read.
    pub name: String,
    pub state: State,
    pub default: bool,
    /// Documents waiting, with the one being printed.
    pub waiting: usize,
    /// Found on the network and kept by CUPS itself: removed, it comes back.
    pub automatic: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Ready,
    Printing,
    Paused,
}

/// A printer that was found and is not added.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Found {
    pub uri: String,
    pub name: String,
    /// What it says about itself, for its driver.
    pub device_id: String,
}

impl Found {
    /// Printers that say themselves what they can do need no driver.
    fn driverless(&self) -> bool {
        self.uri.starts_with("ipp://")
            || self.uri.starts_with("ipps://")
            || (self.uri.starts_with("dnssd://") && self.uri.contains("._ipp"))
    }
}

/// What can be asked for one printer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Add(Found),
    Default(String),
    Resume(String),
    Cancel(String),
    Remove(String),
}

/// Runs a command of CUPS: what it said, or what went wrong.
async fn cups(seconds: u64, program: &str, args: &[&str]) -> Result<String, String> {
    let out = tokio::process::Command::new(program)
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let out = match tokio::time::timeout(Duration::from_secs(seconds), out).await {
        Ok(Ok(out)) => out,
        Ok(Err(_)) => return Err(crate::fl!("printers-off")),
        Err(_) => return Err(crate::fl!("printers-no-answer")),
    };
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    Err(plain(&String::from_utf8_lossy(&out.stderr)))
}

/// What CUPS complains about, as people read it.
fn plain(error: &str) -> String {
    let e = error.to_lowercase();
    if e.contains("scheduler is not running") || e.contains("connection refused") || e.contains("bad file descriptor") {
        crate::fl!("printers-off")
    } else if e.contains("forbidden") || e.contains("unauthorized") || e.contains("not authorized") {
        crate::fl!("printers-admin")
    } else if e.contains("unable to connect") || e.contains("host is down") || e.contains("no route") {
        crate::fl!("printers-no-answer")
    } else {
        crate::fl!("printers-failed", error = error.trim())
    }
}

/// `lpstat` calls it a failure when there is nothing to list.
fn or_nothing(r: Result<String, String>) -> Result<String, String> {
    match r {
        Err(e) if e.contains("No destinations added") => Ok(String::new()),
        r => r,
    }
}

pub async fn printers() -> Result<Vec<Printer>, String> {
    let (list, devices, default, jobs) = tokio::join!(
        cups(10, "lpstat", &["-l", "-p"]),
        cups(10, "lpstat", &["-v"]),
        cups(10, "lpstat", &["-d"]),
        cups(10, "lpstat", &["-o"]),
    );
    Ok(read_printers(&or_nothing(list)?, &or_nothing(devices)?, &default?, &or_nothing(jobs)?))
}

fn read_printers(list: &str, devices: &str, default: &str, jobs: &str) -> Vec<Printer> {
    let default = default.trim().strip_prefix("system default destination: ").unwrap_or_default();
    let mut printers: Vec<Printer> = Vec::new();
    for line in list.lines() {
        if let Some(rest) = line.strip_prefix("printer ") {
            let (id, state) = rest.split_once(' ').unwrap_or((rest, ""));
            let state = if state.starts_with("disabled") {
                State::Paused
            } else if state.starts_with("now printing") {
                State::Printing
            } else {
                State::Ready
            };
            let device = format!("device for {id}: ");
            printers.push(Printer {
                id: id.to_owned(),
                name: id.replace('_', " "),
                state,
                default: id == default,
                // "Office-12  person  1024  date": the name can hold a "-".
                waiting: jobs
                    .lines()
                    .filter_map(|j| j.split_whitespace().next()?.rsplit_once('-'))
                    .filter(|(printer, _)| *printer == id)
                    .count(),
                automatic: devices
                    .lines()
                    .any(|d| d.strip_prefix(&device).is_some_and(|uri| uri.starts_with("implicitclass:"))),
            });
        } else if let (Some(d), Some(p)) = (line.trim().strip_prefix("Description: "), printers.last_mut())
            && !d.is_empty()
            && d != p.id
        {
            p.name = d.to_owned();
        }
    }
    printers
}

/// Looks for printers on the network and on this computer's ports.
pub async fn look() -> Result<Vec<Found>, String> {
    cups(30, "lpinfo", &["--timeout", "8", "-l", "-v"]).await.map(|out| read_found(&out))
}

fn read_found(out: &str) -> Vec<Found> {
    let mut all: Vec<Found> = Vec::new();
    for line in out.lines() {
        if let Some(uri) = line.strip_prefix("Device: uri = ") {
            all.push(Found { uri: uri.trim().to_owned(), ..Found::default() });
        } else if let (Some((key, value)), Some(f)) = (line.split_once('='), all.last_mut()) {
            match key.trim() {
                "info" => f.name = value.trim().to_owned(),
                "device-id" => f.device_id = value.trim().to_owned(),
                _ => {}
            }
        }
    }
    // Without an address it is a way to connect ("ipp"), not a printer.
    all.retain(|f| f.uri.contains("://") && !f.name.is_empty());
    // One printer can be reached in several ways: the best one is enough.
    all.sort_by_key(|f| !f.driverless());
    let mut found: Vec<Found> = Vec::new();
    for f in all {
        if !found.iter().any(|g| g.name == f.name) {
            found.push(f);
        }
    }
    found.sort_by_key(|f| f.name.to_lowercase());
    found
}

/// The ones that were found and are not among `printers` yet.
pub fn not_added<'a>(found: &'a [Found], printers: &[Printer]) -> Vec<&'a Found> {
    found.iter().filter(|f| !printers.iter().any(|p| p.id == queue_name(&f.name) || p.name == f.name)).collect()
}

/// A name CUPS takes: Latin letters, digits and "_".
fn queue_name(name: &str) -> String {
    let mut id = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.is_empty() && !id.ends_with('_') {
            id.push('_');
        }
    }
    let id = id.trim_end_matches('_');
    if id.is_empty() { "Printer".to_owned() } else { id.chars().take(120).collect() }
}

/// `name`, or with a number when another printer has it.
fn free_name(name: &str, taken: &[Printer]) -> String {
    let base = queue_name(name);
    let mut id = base.clone();
    let mut n = 2;
    while taken.iter().any(|p| p.id == id) {
        id = format!("{base}_{n}");
        n += 1;
    }
    id
}

/// The first driver in the answer of `lpinfo -m`.
fn first_driver(out: &str) -> Option<&str> {
    out.lines().filter_map(|l| l.split_whitespace().next()).find(|m| *m != "everywhere" && *m != "raw")
}

pub async fn act(action: Action) -> Result<(), String> {
    match action {
        Action::Add(f) => add(f).await,
        Action::Default(id) => cups(10, "lpadmin", &["-d", &id]).await.map(drop),
        Action::Resume(id) => cups(10, "cupsenable", &[&id]).await.map(drop),
        Action::Cancel(id) => cups(10, "cancel", &["-a", &id]).await.map(drop),
        Action::Remove(id) => cups(10, "lpadmin", &["-x", &id]).await.map(drop),
    }
}

async fn add(f: Found) -> Result<(), String> {
    let printers = printers().await?;
    let id = free_name(&f.name, &printers);
    let driver = if f.driverless() {
        "everywhere".to_owned()
    } else {
        let known = if f.device_id.is_empty() {
            String::new()
        } else {
            cups(30, "lpinfo", &["--device-id", &f.device_id, "-m"]).await.unwrap_or_default()
        };
        first_driver(&known).ok_or_else(|| crate::fl!("printers-no-driver", name = f.name.as_str()))?.to_owned()
    };
    cups(60, "lpadmin", &["-p", &id, "-D", &f.name, "-v", &f.uri, "-m", &driver, "-E"]).await?;
    // The first printer is the one to print on.
    if !printers.iter().any(|p| p.default) {
        cups(10, "lpadmin", &["-d", &id]).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "printer Office_Printer disabled since Tue Dec 29 06:18:36 2026 -\n\tPaused\n\tForm mounted:\n\tDescription: Εκτυπωτής γραφείου\n\tAlerts: paused\nprinter HP-Laser_2 is idle.  enabled since Tue Dec 29 06:18:36 2026\n\tDescription: HP-Laser_2\nprinter Hall now printing Hall-7.  enabled since Tue Dec 29 06:18:36 2026\n\tDescription: \n";

    #[test]
    fn reads_the_printers_as_cups_lists_them() {
        let devices = "device for Office_Printer: /dev/null\ndevice for HP-Laser_2: implicitclass://HP-Laser_2/\n";
        let jobs = "Office_Printer-1        iliada            1024   Tue Dec 29 06:18:36 2026\n\
                    Office_Printer-2        iliada            1024   Tue Dec 29 06:18:36 2026\n\
                    Hall-7   iliada   1024   Tue Dec 29 06:18:36 2026\n";
        let p = read_printers(LIST, devices, "system default destination: Office_Printer\n", jobs);
        let seen: Vec<_> = p.iter().map(|p| (p.name.as_str(), p.state, p.default, p.waiting, p.automatic)).collect();
        assert_eq!(
            seen,
            [
                ("Εκτυπωτής γραφείου", State::Paused, true, 2, false),
                ("HP-Laser 2", State::Ready, false, 0, true),
                ("Hall", State::Printing, false, 1, false),
            ]
        );
    }

    #[test]
    fn no_printers_is_not_a_problem() {
        let nothing = Err(plain("lpstat: No destinations added.\n"));
        assert_eq!(or_nothing(nothing), Ok(String::new()));
        assert!(read_printers("", "", "no system default destination\n", "").is_empty());
        assert!(or_nothing(Err(plain("lpstat: Scheduler is not running."))).is_err());
    }

    #[test]
    fn finds_printers_and_not_ways_to_connect() {
        let out = "Device: uri = ipp\n        class = network\n        info = Internet Printing Protocol (ipp)\n        device-id = \n\
            Device: uri = socket://192.0.2.5:9100\n        info = Brother HL\n        device-id = MFG:Brother;MDL:HL;\n\
            Device: uri = dnssd://Brother%20HL._ipp._tcp.local/?uuid=1\n        info = Brother HL\n        device-id = \n\
            Device: uri = usb://Canon/LBP?serial=1\n        info = Canon LBP\n        device-id = MFG:Canon;MDL:LBP;\n";
        let found = read_found(out);
        assert_eq!(found.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Brother HL", "Canon LBP"]);
        // The way that needs no driver.
        assert!(found[0].uri.starts_with("dnssd://") && found[0].driverless());
        assert!(!found[1].driverless());
        assert_eq!(found[1].device_id, "MFG:Canon;MDL:LBP;");
        // CUPS adds some by itself, under its own form of the name.
        let added = [Printer { id: "Brother_HL".into(), name: "Brother HL".into(), ..Printer::default() }];
        assert_eq!(not_added(&found, &added), [&found[1]]);
    }

    #[test]
    fn a_name_that_cups_takes() {
        assert_eq!(queue_name("HP LaserJet (2nd floor)"), "HP_LaserJet_2nd_floor");
        assert_eq!(queue_name("Εκτυπωτής"), "Printer");
        let taken = [Printer { id: "Printer".into(), ..Printer::default() }];
        assert_eq!(free_name("Εκτυπωτής", &taken), "Printer_2");
    }

    #[test]
    fn a_driver_is_picked_from_the_matching_ones() {
        assert_eq!(
            first_driver("everywhere IPP Everywhere\ndrv:///x/laser.drv/a.ppd A laser\n"),
            Some("drv:///x/laser.drv/a.ppd")
        );
        assert_eq!(first_driver(""), None);
    }
}
