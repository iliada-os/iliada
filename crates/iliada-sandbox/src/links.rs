//! Links an app opens go to the person's browser.
//!
//! A sandboxed app cannot start the browser, so a link in a mail and "Sign
//! in" in an editor did nothing. Inside, `xdg-open` (and GTK's own way, a
//! desktop entry for web links) writes the address into a pipe; `iliada-run`
//! reads it outside and opens it. Only web and mail addresses, and not many
//! at once. Only apps with the internet get this: for the others an address
//! would be a way to send something out.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Where the app finds it.
pub const GUEST_LINKS: &str = "/run/iliada/links";
/// One write of this size arrives in one piece (`PIPE_BUF`).
const LONGEST: usize = 4096;

const XDG_OPEN: &str = r#"#!/bin/sh
for link in "$@"; do
  case "$link" in
    http://* | https://* | mailto:*) printf '%s\n' "$link" > /run/iliada/links/pipe ;;
    *) exit 3 ;;
  esac
done
"#;
const ENTRY: &str = "[Desktop Entry]\nType=Application\nName=Links\nNoDisplay=true\nExec=/run/iliada/links/bin/xdg-open %u\nMimeType=x-scheme-handler/http;x-scheme-handler/https;x-scheme-handler/mailto;\n";
const DEFAULTS: &str = "[Default Applications]\nx-scheme-handler/http=iliada-links.desktop\nx-scheme-handler/https=iliada-links.desktop\nx-scheme-handler/mailto=iliada-links.desktop\n";

/// The folder for one start of an app; gone when this is dropped.
#[derive(Debug)]
pub struct Links(PathBuf);

impl Links {
    pub fn folder(&self) -> &Path {
        &self.0
    }
}

impl Drop for Links {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Makes the folder and opens what comes, with `open`, until the program ends.
pub fn start(runtime: &Path, open: impl Fn(&str) + Send + 'static) -> io::Result<Links> {
    let dir = runtime.join("iliada/links").join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin"))?;
    std::fs::create_dir_all(dir.join("share/applications"))?;
    let links = Links(dir);
    let program = links.0.join("bin/xdg-open");
    std::fs::write(&program, XDG_OPEN)?;
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))?;
    std::fs::write(links.0.join("share/applications/iliada-links.desktop"), ENTRY)?;
    std::fs::write(links.0.join("share/applications/mimeapps.list"), DEFAULTS)?;
    let pipe = links.0.join("pipe");
    rustix::fs::mknodat(rustix::fs::CWD, &pipe, rustix::fs::FileType::Fifo, 0o600.into(), 0)?;
    // Also open for writing, so it never ends when the app closes its side.
    let pipe = File::options().read(true).write(true).open(pipe)?;
    std::thread::spawn(move || listen(pipe, open));
    Ok(links)
}

fn listen(pipe: impl Read, open: impl Fn(&str)) {
    let mut pipe = BufReader::new(pipe);
    let mut few = Few::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        match (&mut pipe).take(LONGEST as u64).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if let Some(link) = link(&line)
            && few.one_more(Instant::now())
        {
            open(link);
        }
    }
}

/// A line that is a whole web or mail address, and nothing else.
fn link(line: &[u8]) -> Option<&str> {
    let link = std::str::from_utf8(line.strip_suffix(b"\n")?).ok()?;
    let known = ["http://", "https://", "mailto:"].iter().any(|s| link.len() > s.len() && link.starts_with(s));
    (known && !link.contains(|c: char| c.is_control() || c.is_whitespace())).then_some(link)
}

/// Five at once, then one every two seconds: a person can click no faster,
/// and an app cannot fill the screen with pages.
#[derive(Debug, Default)]
struct Few(Vec<Instant>);

impl Few {
    fn one_more(&mut self, now: Instant) -> bool {
        self.0.retain(|t| now.duration_since(*t) < Duration::from_secs(10));
        let room = self.0.len() < 5;
        if room {
            self.0.push(now);
        }
        room
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_mail_addresses_are_opened() {
        assert_eq!(link(b"https://example.org/a?b=c%20d\n"), Some("https://example.org/a?b=c%20d"));
        assert_eq!(link(b"mailto:me@example.org\n"), Some("mailto:me@example.org"));
        for no in [
            &b"file:///etc/passwd\n"[..],
            b"/usr/bin/x\n",
            b"--help\n",
            b"https://\n",
            b"https://a b\n",
            b"https://a\x1b[1m\n",
            b"https://cut-off",
            b"\n",
        ] {
            assert_eq!(link(no), None, "{:?}", String::from_utf8_lossy(no));
        }
    }

    #[test]
    fn a_flood_of_pages_is_stopped() {
        let mut few = Few::default();
        let now = Instant::now();
        assert_eq!((0..50).filter(|_| few.one_more(now)).count(), 5);
        assert!(few.one_more(now + Duration::from_secs(11)));
    }

    #[test]
    fn what_the_app_writes_is_opened_outside() {
        let t = tempfile::tempdir().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let links = start(t.path(), move |l| tx.send(l.to_owned()).unwrap()).unwrap();
        // The script writes to its place in the sandbox; here, to the real one.
        let script = XDG_OPEN.replace(GUEST_LINKS, &links.folder().display().to_string());
        let run = |arg: &str| std::process::Command::new("sh").args(["-c", &script, "xdg-open", arg]).status().unwrap();
        assert!(!run("/etc/passwd").success());
        assert!(run("https://example.org/one").success());
        assert!(run("https://example.org/two").success());
        let next = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!([next(), next()], ["https://example.org/one", "https://example.org/two"]);
        let folder = links.folder().to_owned();
        drop(links);
        assert!(!folder.exists());
    }
}
