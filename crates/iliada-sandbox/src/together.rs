//! Copies of one app find each other.
//!
//! Each start of an app has a sandbox of its own, so a second one could not
//! see the first: with Firefox open, a link said "Firefox is already
//! running, but is not responding". The copies that run at the same time now
//! share a temporary folder and a small D-Bus of their own, which is how
//! programs hand a link or a document to the copy that is open.
//!
//! That bus is the app's alone. Nothing of the desktop is on it, and it
//! starts no programs, so the app reaches nothing it could not reach before.
//!
//! In `$XDG_RUNTIME_DIR/iliada/together/<app>`:
//! - `gate`: held for a moment while a copy joins or leaves;
//! - `users`: held (shared) by every copy, so the first knows it is the first
//!   and the last clears up. The system lets go of it however a copy ends;
//! - `grants`: what the copies may use; a start with other rights stays apart;
//! - `bus`, `bus.conf`, `bus.pid`: the bus.

use std::fs::{self, File};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result};
use rustix::fs::{FlockOperation, flock};

use crate::{Grants, NetworkPolicy};

/// The bus, as the app sees it.
pub const GUEST_BUS: &str = "/run/user/app/bus";

/// This copy's place among the app's copies, until it is dropped.
#[derive(Debug)]
pub struct Together {
    dir: PathBuf,
    /// The copies' `/tmp`.
    pub tmp: PathBuf,
    /// The copies' bus, if it could be started.
    pub bus: Option<PathBuf>,
    users: Option<File>,
}

impl Together {
    /// Join the copies of `app` that are running, or be the first. `None`
    /// when this start has to stay apart: a copy is running that may use
    /// other things, or that cannot see the files opened (`seen`).
    pub fn join(runtime: &Path, tmp: &Path, app: &str, rights: &str, seen: bool) -> Result<Option<Self>> {
        let dir = runtime.join("iliada/together").join(app);
        private_dir(&dir)?;
        let _gate = gate(&dir)?;
        let users = File::create(dir.join("users"))?;
        if flock(&users, FlockOperation::NonBlockingLockExclusive).is_ok() {
            // Nobody else: what an earlier copy left is of no use.
            clear(&dir, tmp);
            private_dir(tmp)?;
            fs::write(dir.join("grants"), rights)?;
            if let Err(e) = start_bus(&dir) {
                tracing::warn!("no bus for the copies of {app}: {e:#}");
            }
        } else if !seen || fs::read_to_string(dir.join("grants")).map_or(true, |g| g != rights) {
            return Ok(None);
        }
        flock(&users, FlockOperation::LockShared)?;
        let bus = dir.join("bus");
        let bus = std::os::unix::net::UnixStream::connect(&bus).is_ok().then_some(bus);
        Ok(Some(Self { dir, tmp: tmp.to_owned(), bus, users: Some(users) }))
    }
}

impl Drop for Together {
    fn drop(&mut self) {
        let Ok(_gate) = gate(&self.dir) else { return };
        // Said, not only closed: a program that is being started at this
        // moment has a copy of the open file, which would keep the place.
        let leave = |users: &File| {
            let _ = flock(users, FlockOperation::Unlock);
        };
        if let Some(users) = self.users.take() {
            leave(&users);
        }
        if let Ok(users) = File::create(self.dir.join("users"))
            && flock(&users, FlockOperation::NonBlockingLockExclusive).is_ok()
        {
            clear(&self.dir, &self.tmp);
            leave(&users);
        }
    }
}

/// What a copy may use, to compare. Not the proxy to the accessibility bus
/// and the pipe for links: every start has its own.
pub fn rights(grants: &Grants, network: NetworkPolicy) -> String {
    format!("{network:?} {:?}", Grants { a11y: None, links: None, ..grants.clone() })
}

/// Wait for another start of `app` that is asking the person something, so
/// they are asked once; hold the result until the answers are saved.
pub fn one_question_at_a_time(runtime: &Path, app: &str) -> Result<File> {
    let dir = runtime.join("iliada/asking");
    private_dir(&dir)?;
    let file = File::create(dir.join(app))?;
    flock(&file, FlockOperation::LockExclusive)?;
    Ok(file)
}

/// How the app sees a file opened with it, when it is in a folder the app
/// may use: `~/Documents/a.odt` is `/home/app/Documents/a.odt`. `None` for
/// any other file, which is let in on its own.
pub fn seen_as(file: &Path, folders: &[(PathBuf, String)]) -> Option<PathBuf> {
    // Where it really is: a link that leads out of the folder leads nowhere
    // for the app.
    let file = file.canonicalize().ok()?;
    folders.iter().find_map(|(dir, name)| {
        let rest = file.strip_prefix(dir.canonicalize().ok()?).ok()?;
        Some(Path::new("/home/app").join(name).join(rest))
    })
}

fn private_dir(dir: &Path) -> Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).with_context(|| format!("creating {}", dir.display()))
}

fn gate(dir: &Path) -> Result<File> {
    let gate = File::create(dir.join("gate"))?;
    flock(&gate, FlockOperation::LockExclusive)?;
    Ok(gate)
}

/// Stop the bus and empty the temporary folder. Only while no copy runs.
fn clear(dir: &Path, tmp: &Path) {
    let conf = dir.join("bus.conf");
    // At once: closing in its own time, it could take the next one's socket
    // with it.
    if let Ok(pid) = fs::read_to_string(dir.join("bus.pid")) {
        // Its number may be another program's by now.
        let ours = fs::read(format!("/proc/{}/cmdline", pid.trim()))
            .is_ok_and(|c| String::from_utf8_lossy(&c).contains(&*conf.to_string_lossy()));
        if ours && let Some(pid) = pid.trim().parse().ok().and_then(rustix::process::Pid::from_raw) {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
        }
    }
    for left in ["bus.pid", "bus.conf", "bus"] {
        let _ = fs::remove_file(dir.join(left));
    }
    let _ = fs::remove_dir_all(tmp);
}

/// The bus's rules: whoever is on it may talk to the others. No folder of
/// services, so it can start nothing.
fn bus_conf(socket: &Path) -> String {
    let path = iliada_bundle::trash::percent_encode(&socket.to_string_lossy());
    format!(
        r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path={path}</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#
    )
}

fn start_bus(dir: &Path) -> Result<()> {
    let (conf, socket) = (dir.join("bus.conf"), dir.join("bus"));
    fs::write(&conf, bus_conf(&socket))?;
    let mut child = Command::new("dbus-daemon")
        .arg("--nofork")
        .arg("--nopidfile")
        .arg(format!("--config-file={}", conf.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // It stays for the other copies when this one ends.
        .process_group(0)
        .spawn()
        .context("starting dbus-daemon")?;
    fs::write(dir.join("bus.pid"), child.id().to_string())?;
    for _ in 0..200 {
        if std::os::unix::net::UnixStream::connect(&socket).is_ok() {
            return Ok(());
        }
        if let Some(status) = child.try_wait()? {
            anyhow::bail!("dbus-daemon ended: {status}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    anyhow::bail!("dbus-daemon did not start in time")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_share_until_the_last_one_ends() {
        let d = tempfile::tempdir().unwrap();
        let (run, tmp) = (d.path().join("run"), d.path().join("tmp"));
        let join = |g: &Grants, seen| {
            let rights = rights(g, NetworkPolicy::Nat);
            Together::join(&run, &tmp, "org.example.web", &rights, seen).unwrap()
        };
        let may = Grants::default();
        // The first may open anything: it is let in with it.
        let first = join(&may, false).expect("the first copy");
        fs::write(tmp.join("socket"), "x").unwrap();
        let second = join(&may, true).expect("a second copy joins");
        assert!(tmp.join("socket").exists(), "joining keeps what the first made");
        assert!(join(&may, false).is_none(), "a file the first cannot see");
        let camera = Grants { camera: true, ..Grants::default() };
        assert!(join(&camera, true).is_none(), "other rights");
        assert_ne!(rights(&may, NetworkPolicy::Nat), rights(&may, NetworkPolicy::None));
        // The proxy to the accessibility bus differs in every start.
        let a11y = Grants { a11y: Some("/run/x.sock".into()), ..Grants::default() };
        drop(join(&a11y, true).expect("the same rights"));

        drop(first);
        assert!(tmp.join("socket").exists(), "the second is still there");
        assert!(join(&may, true).is_some());
        drop(second);
        assert!(!tmp.exists(), "the last one clears up");
        assert!(join(&camera, false).is_some(), "and anyone can be the first again");
    }

    #[test]
    fn a_program_that_is_starting_does_not_keep_the_place() {
        let d = tempfile::tempdir().unwrap();
        let tmp = d.path().join("tmp");
        let join = || Together::join(&d.path().join("run"), &tmp, "org.example.web", "x", true).unwrap();
        let only = join().unwrap();
        // What a program has between its start and its first instruction.
        let _starting = only.users.as_ref().unwrap().try_clone().unwrap();
        drop(only);
        assert!(!tmp.exists(), "the last one clears up");
    }

    #[test]
    fn one_start_asks_and_the_other_waits() {
        let d = tempfile::tempdir().unwrap();
        let asking = one_question_at_a_time(d.path(), "org.example.web").unwrap();
        let (dir, (tx, rx)) = (d.path().to_owned(), std::sync::mpsc::channel());
        std::thread::spawn(move || {
            let _second = one_question_at_a_time(&dir, "org.example.web").unwrap();
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "it waits for the answer");
        drop(asking);
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
    }

    #[test]
    fn files_in_an_allowed_folder_have_the_apps_own_path() {
        let d = tempfile::tempdir().unwrap();
        let docs = d.path().join("Documents");
        fs::create_dir_all(docs.join("work")).unwrap();
        fs::write(docs.join("work/two words.rtf"), "x").unwrap();
        fs::write(d.path().join("secret.rtf"), "x").unwrap();
        std::os::unix::fs::symlink(d.path().join("secret.rtf"), docs.join("link.rtf")).unwrap();
        let may = [(docs.clone(), "Documents".to_owned())];
        assert_eq!(
            seen_as(&docs.join("work/two words.rtf"), &may),
            Some("/home/app/Documents/work/two words.rtf".into())
        );
        assert_eq!(seen_as(&d.path().join("secret.rtf"), &may), None);
        assert_eq!(seen_as(&docs.join("link.rtf"), &may), None, "it leads out of the folder");
        assert_eq!(seen_as(&docs.join("work/two words.rtf"), &[]), None);
    }

    #[test]
    fn the_bus_starts_no_programs() {
        let conf = bus_conf(Path::new("/run/user/1000/iliada/together/a/bus"));
        assert!(!conf.contains("servicedir") && !conf.contains("servicehelper") && !conf.contains("<include"));
        assert!(conf.contains("unix:path=/run/user/1000/iliada/together/a/bus<"), "{conf}");
    }
}
