//! Send feedback: what someone wrote about Iliada, to the people who make it
//! (Settings → About, `iliada feedback`, Homer). It goes to iliada-os.com,
//! which files it in a private list. Nothing about the person or the computer
//! goes along but the version, and what they add themselves: a way to reach
//! them, and the recent errors, without names, files or addresses.

use std::net::IpAddr;
use std::time::Duration;

use serde_json::{Value, json};

const WHERE: &str = "https://iliada-os.com/api/feedback";
/// What the receiving side takes, in UTF-16 units.
pub const LONGEST: usize = 4000;
const ERROR_LINES: usize = 40;
const ERROR_CHARS: usize = 12_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotSent {
    Empty,
    TooLong,
    /// The answer would reach nobody.
    WrongEmail,
    /// Many in an hour from here.
    TooMany,
    NoConnection,
    /// Their side had a problem.
    Failed,
}

impl std::fmt::Display for NotSent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            NotSent::Empty => "there is nothing to send: write what is wrong or missing",
            NotSent::TooLong => "that is too long to send: keep it under 4000 letters",
            NotSent::WrongEmail => "that is no email address to answer to: correct it, or leave it out",
            NotSent::TooMany => "a lot was sent from here already: try again in an hour",
            NotSent::NoConnection => "it was not sent: no connection to iliada-os.com",
            NotSent::Failed => "it was not sent: iliada-os.com could not take it. Try again later",
        })
    }
}

impl std::error::Error for NotSent {}

/// Sends `text`; `errors` is what [`recent_errors`] gave, as they saw it.
pub async fn send(text: &str, contact: Option<&str>, errors: Option<&str>) -> Result<(), NotSent> {
    let to = std::env::var("ILIADA_FEEDBACK_URL").unwrap_or_else(|_| WHERE.to_owned());
    send_to(&to, text, contact, errors).await
}

async fn send_to(to: &str, text: &str, contact: Option<&str>, errors: Option<&str>) -> Result<(), NotSent> {
    let text = text.trim();
    if text.is_empty() {
        return Err(NotSent::Empty);
    }
    if text.encode_utf16().count() > LONGEST {
        return Err(NotSent::TooLong);
    }
    let contact = contact.unwrap_or_default().trim();
    if !contact.is_empty() && !is_email(contact) {
        return Err(NotSent::WrongEmail);
    }
    let body = json!({ "text": text, "version": version(), "contact": contact, "log": errors.unwrap_or_default() });
    let client = reqwest::Client::builder()
        .user_agent("iliada")
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| NotSent::Failed)?;
    let answer = client.post(to).json(&body).send().await.map_err(|_| NotSent::NoConnection)?;
    match answer.status().as_u16() {
        201 => Ok(()),
        429 => Err(NotSent::TooMany),
        _ => Err(NotSent::Failed),
    }
}

/// "me@example.com". The website keeps 100 letters of it.
fn is_email(w: &str) -> bool {
    let Some((who, at)) = w.split_once('@') else { return false };
    let parts: Vec<&str> = at.split('.').collect();
    !who.is_empty()
        && parts.len() > 1
        && parts.iter().all(|p| !p.is_empty())
        && !at.contains('@')
        && w.chars().count() <= 100
        && !w.chars().any(char::is_whitespace)
}

/// Iliada's version, as About shows it.
fn version() -> String {
    let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let version = os.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or_default();
    version.trim_matches('"').chars().take(40).collect()
}

/// The last errors since the computer started, one on each line, without
/// names, files or addresses. Empty when there are none.
pub async fn recent_errors() -> String {
    let journal = tokio::process::Command::new("journalctl")
        .args(["--boot", "--priority=err", "--output=json", "--output-fields=SYSLOG_IDENTIFIER,MESSAGE"])
        .args(["--lines=400", "--quiet", "--no-pager"])
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let Ok(Ok(out)) = tokio::time::timeout(Duration::from_secs(10), journal).await else { return String::new() };
    let read = |f: &str| std::fs::read_to_string(f).unwrap_or_default();
    let names = names(&read("/etc/passwd"), &read("/proc/sys/kernel/hostname"));
    errors_in(&String::from_utf8_lossy(&out.stdout), &names)
}

fn errors_in(journal: &str, names: &[String]) -> String {
    let mut lines: Vec<String> = vec![];
    for entry in journal.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        let Some(message) = entry["MESSAGE"].as_str() else { continue };
        let program = entry["SYSLOG_IDENTIFIER"].as_str().unwrap_or("?");
        for line in message.lines().filter(|l| !l.trim().is_empty() && !is_noise(l)).take(8) {
            let line: String = format!("{program}: {line}").chars().take(400).collect();
            let line = without_names(&line, names);
            // The same one again and again says nothing new.
            lines.retain(|l| *l != line);
            lines.push(line);
        }
    }
    let mut kept: Vec<String> = vec![];
    let mut room = ERROR_CHARS;
    for line in lines.into_iter().rev().take(ERROR_LINES) {
        let Some(left) = room.checked_sub(line.chars().count() + 1) else { break };
        room = left;
        kept.push(line);
    }
    kept.reverse();
    kept.join("\n")
}

/// D-Bus says this some twenty times at every sign-in, and means nothing.
fn is_noise(line: &str) -> bool {
    line.starts_with("Ignoring duplicate name '")
}

/// What people here and the computer are called, in small letters. "iliada"
/// is every new computer's name, and the start of our programs' names.
fn names(passwd: &str, hostname: &str) -> Vec<String> {
    let mut names = vec![hostname.trim().to_lowercase()];
    for line in passwd.lines() {
        let f: Vec<&str> = line.split(':').collect();
        // Nix's 32 "Nix build user" cannot sign in: no people.
        let person = f.get(2).and_then(|uid| uid.parse::<u32>().ok()).is_some_and(|uid| (1000..60_000).contains(&uid))
            && !f.get(6).is_some_and(|shell| shell.ends_with("/nologin") || shell.ends_with("/false"));
        if let (true, Some(name), Some(full)) = (person, f.first(), f.get(4)) {
            names.push(name.to_lowercase());
            names.extend(full.split([' ', ',']).filter(|w| w.chars().count() > 2).map(str::to_lowercase));
        }
    }
    names.retain(|n| !n.is_empty() && n != "iliada" && n != "localhost");
    // "anna-maria" before "anna".
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    names.dedup();
    names
}

/// Folders that hold people's own files.
const THEIRS: [&str; 6] = ["/home/", "/root/", "/run/media/", "/media/", "/mnt/", "~/"];

/// `line` without what tells whose computer it is.
fn without_names(line: &str, names: &[String]) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        // A file's name in quotes can have spaces.
        if ['"', '\'', '`', '‘', '“'].contains(&c) {
            let after = &rest[c.len_utf8()..];
            let end = match c {
                '‘' => '’',
                '“' => '”',
                '`' if !after.contains('`') => '\'',
                c => c,
            };
            if THEIRS.iter().any(|t| after.trim_start_matches("file://").starts_with(t)) {
                out.push(c);
                out.push_str("<file>");
                rest = after.find(end).map_or("", |at| &after[at..]);
                // The closing one is no opening one.
                if let Some(end) = rest.chars().next() {
                    out.push(end);
                    rest = &rest[end.len_utf8()..];
                }
                continue;
            }
        }
        let between = |c: char| c.is_whitespace() || "\"'`‘’“”()[]{}<>,;=|".contains(c);
        if between(c) {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let mut end = rest.find(between).unwrap_or(rest.len());
        if rest[..end].contains("://") {
            // A web address goes on after "=" and the like.
            end = rest.find(|c: char| c.is_whitespace() || "\"'`<>()".contains(c)).unwrap_or(rest.len());
        }
        // "path:/home/…" as well as "/home/…". Without quotes nothing tells a
        // space in the file's name from the end of it: all goes, up to ": ".
        if THEIRS.iter().any(|t| rest[..end].contains(t)) {
            out.push_str("<file>");
            rest = rest.find(": ").map_or("", |at| &rest[at..]);
            continue;
        }
        out.push_str(&word(&rest[..end], names));
        rest = &rest[end..];
    }
    out
}

fn word(w: &str, names: &[String]) -> String {
    let bare = w.trim_end_matches(['.', ',', ':', '!', '?']);
    let ending = &w[bare.len()..];
    let is_address = bare.contains("://") || is_ip(bare) || is_hardware(bare);
    let is_email = bare.split_once('@').is_some_and(|(who, at)| !who.is_empty() && at.contains('.'))
        // A service with a part after the @ is no email.
        && ![".service", ".socket", ".timer", ".slice"].iter().any(|s| bare.ends_with(s));
    if is_address || is_email {
        return format!("<address>{ending}");
    }
    if is_long_number(bare) {
        return format!("<number>{ending}");
    }
    let mut w = w.to_owned();
    for name in names {
        w = without(&w, name);
    }
    w
}

/// Every `name` in `w` that is not part of a longer word.
fn without(w: &str, name: &str) -> String {
    let (letters, name): (Vec<char>, Vec<char>) = (w.chars().collect(), name.chars().collect());
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let part = |at: Option<&char>| at.is_some_and(|c| c.is_alphanumeric());
    let mut out = String::new();
    let mut i = 0;
    while i < letters.len() {
        let end = i + name.len();
        let here = end <= letters.len()
            && letters[i..end].iter().zip(&name).all(|(a, b)| same(*a, *b))
            && !part(i.checked_sub(1).and_then(|b| letters.get(b)))
            && !part(letters.get(end));
        if here {
            out.push_str("<name>");
            i = end;
        } else {
            out.push(letters[i]);
            i += 1;
        }
    }
    out
}

/// "192.0.2.7", "192.0.2.7:443", "192.0.2.0/24", "fe80::1%wlan0".
fn is_ip(w: &str) -> bool {
    let w = w.split(['/', '%']).next().unwrap_or(w);
    w.len() > 2 && (w.parse::<IpAddr>().is_ok() || w.parse::<std::net::SocketAddr>().is_ok())
}

/// A network card or a Bluetooth device: "02:00:5e:10:00:01".
fn is_hardware(w: &str) -> bool {
    [':', '-', '_'].iter().any(|by| {
        let parts: Vec<&str> = w.split(*by).collect();
        let parts = parts.strip_prefix(&["dev"]).unwrap_or(&parts);
        parts.len() == 6 && parts.iter().all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
    })
}

/// A disk's or a computer's own number.
fn is_long_number(w: &str) -> bool {
    let digits = w.chars().filter(char::is_ascii_hexdigit).count();
    digits >= 24 && w.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const PASSWD: &str = "root:x:0:0:System administrator:/root:/bin/sh\n\
        anna:x:1000:100:Anna-Maria Pappa,,,:/home/anna:/bin/sh\n\
        iliada:x:1001:100::/home/iliada:/bin/sh\n\
        nixbld1:x:30001:30000:Nix build user 1:/var/empty:/run/current-system/sw/bin/nologin\n\
        nobody:x:65534:65534:Unprivileged account:/var/empty:/bin/sh";

    #[test]
    fn errors_say_nothing_about_whose_computer_it_is() {
        let names = names(PASSWD, "Annas-Laptop\n");
        for (line, want) in [
            ("could not open /home/anna/Taxes/2026.pdf: denied", "could not open <file>: denied"),
            ("could not open /home/anna/My taxes, 2026.pdf: denied", "could not open <file>: denied"),
            ("reading /home/anna/My taxes 2026.pdf failed", "reading <file>"),
            ("no file \"/home/anna/My taxes 2026.pdf\" here", "no file \"<file>\" here"),
            ("open 'file:///run/media/anna/USB disk/a b.txt'", "open '<file>'"),
            ("cannot stat ‘/mnt/Old photos/x’, sorry", "cannot stat ‘<file>’, sorry"),
            ("path:/home/anna/x", "<file>"),
            ("session opened for user anna(uid=1000) by ANNA.", "session opened for user <name>(uid=1000) by <name>."),
            ("anna@annas-laptop: hello Pappa", "<name>@<name>: hello <name>"),
            ("mail from anna.p@example.com failed", "mail from <address> failed"),
            ("connect to 192.0.2.7:443 (fe80::1%wlan0) failed.", "connect to <address> (<address>) failed."),
            ("GET https://example.com/anna?q=secret, 404", "GET <address>, 404"),
            ("bluez dev_02_00_5E_10_00_01 and 02:00:5e:10:00:01", "bluez <address> and <address>"),
            ("disk 6f1b2c3d-0000-4000-8000-1234567890ab lost", "disk <number> lost"),
        ] {
            assert_eq!(without_names(line, &names), want);
        }
        // What helps stays.
        for line in [
            "user@1000.service: Failed with result 'exit-code'.",
            "iliada-searchd: panicked at crates/iliada-search/src/lib.rs:263:9:",
            "/nix/store/abc-cosmic-comp-1.11.0/bin/cosmic-comp: at 12:30:05",
            "a user could not build /nix/store/abc-x",
            "annals of i915 0000:00:02.0: [drm] *ERROR* CPU pipe A",
        ] {
            assert_eq!(without_names(line, &names), line);
        }
    }

    #[test]
    fn the_last_errors_are_kept_and_each_once() {
        let entry = |m: &str| json!({ "SYSLOG_IDENTIFIER": "app", "MESSAGE": m }).to_string();
        let mut journal = vec![entry("again"), "{broken".into(), json!({ "MESSAGE": [1, 2] }).to_string()];
        journal.extend((0..60).map(|i| entry(&format!("problem {i}"))));
        journal.push(entry("again"));
        journal.push(entry("Ignoring duplicate name 'org.a11y.Bus' in service file '/nix/store/x'"));
        let errors = errors_in(&journal.join("\n"), &[]);
        let lines: Vec<&str> = errors.lines().collect();
        assert_eq!((lines.len(), lines[0], lines[39]), (40, "app: problem 21", "app: again"));
        assert_eq!(errors_in("", &[]), "");
        // Long ones never make it more than the other side takes.
        let long = |i: usize| entry(&format!("{i} {}", "λ".repeat(2000)));
        let errors = errors_in(&(0..60).map(long).collect::<Vec<_>>().join("\n"), &[]);
        assert!(errors.chars().count() <= ERROR_CHARS && errors.lines().count() > 20);
    }

    /// Answers one request with `status`; gives back what came.
    async fn site(status: &'static str) -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let to = format!("http://{}/api/feedback", listener.local_addr().unwrap());
        let got = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut got = vec![];
            let mut buf = [0; 4096];
            while !got.ends_with(b"}") {
                let n = s.read(&mut buf).await.unwrap();
                got.extend_from_slice(&buf[..n]);
            }
            let answer = format!("HTTP/1.1 {status}\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}");
            s.write_all(answer.as_bytes()).await.unwrap();
            String::from_utf8(got).unwrap()
        });
        (to, got)
    }

    #[tokio::test]
    async fn what_they_wrote_is_sent_and_a_failure_is_said() {
        let (to, got) = site("201 Created").await;
        send_to(&to, " Ο ήχος κόβεται ", Some("me@example.com"), None).await.unwrap();
        let got = got.await.unwrap();
        let body: Value = serde_json::from_str(got.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert!(got.starts_with("POST /api/feedback") && got.to_lowercase().contains("content-type: application/json"));
        assert_eq!(
            (&body["text"], &body["contact"], &body["log"]),
            (&json!("Ο ήχος κόβεται"), &json!("me@example.com"), &json!(""))
        );

        for (status, why) in [("429 Too Many Requests", NotSent::TooMany), ("502 Bad Gateway", NotSent::Failed)] {
            let (to, _got) = site(status).await;
            assert_eq!(send_to(&to, "hi", None, None).await, Err(why));
        }
        let closed = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", l.local_addr().unwrap())
        };
        assert_eq!(send_to(&closed, "hi", None, None).await, Err(NotSent::NoConnection));
        assert_eq!(send_to(&closed, " \n", None, None).await, Err(NotSent::Empty));
        for wrong in ["not-an-email", "@example.com", "me@example", "me@example.", "me@a@b.com", "me and@b.com"] {
            assert_eq!(send_to(&closed, "hi", Some(wrong), None).await, Err(NotSent::WrongEmail), "{wrong}");
        }
        assert_eq!(send_to(&closed, &"😀".repeat(2001), None, None).await, Err(NotSent::TooLong));
    }
}
