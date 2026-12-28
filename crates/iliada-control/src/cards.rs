//! The text format that address books (vCard) and calendars (iCalendar)
//! share: `NAME;PARAM=x:value` lines, long ones folded, in blocks from
//! `BEGIN:X` to `END:X`. And the folder on this computer that holds them,
//! one file for each contact or event, so any other program can read them.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use iliada_bundle::trash::move_to_trash;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// In capitals, without a group ("item1.EMAIL" is "EMAIL").
    pub name: String,
    pub params: Vec<(String, String)>,
    /// As written: see [`plain`].
    pub value: String,
}

impl Line {
    /// All values of a parameter ("TYPE=CELL,VOICE", or a bare "CELL" as old
    /// phones write it), in small letters.
    pub fn types(&self) -> Vec<String> {
        let of = |(k, v): &(String, String)| (k == "TYPE" || k.is_empty()).then(|| v.to_lowercase());
        self.params.iter().filter_map(of).flat_map(|v| v.split(',').map(str::to_owned).collect::<Vec<_>>()).collect()
    }

    pub fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

/// The lines, put together again where they were folded.
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // An old phone's way (vCard 2.1): "=" at the end, and the text goes on.
    let mut goes_on = false;
    for line in text.trim_start_matches('\u{feff}').split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        match out.last_mut() {
            Some(last) if goes_on => {
                last.pop();
                last.push_str(line);
            }
            Some(last) if line.starts_with([' ', '\t']) => last.push_str(&line[1..]),
            _ => out.push(line.to_owned()),
        }
        goes_on = out.last().is_some_and(|l| {
            l.ends_with('=') && l.split(':').next().is_some_and(|h| h.to_uppercase().contains("QUOTED-PRINTABLE"))
        });
    }
    out.retain(|l| !l.trim().is_empty());
    out
}

pub fn parse(line: &str) -> Option<Line> {
    let mut quoted = false;
    let mut cuts = Vec::new();
    let mut colon = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => cuts.push(i),
            ':' if !quoted => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let mut parts = Vec::new();
    let mut from = 0;
    for cut in cuts.into_iter().chain([colon]) {
        parts.push(&line[from..cut]);
        from = cut + 1;
    }
    let mut parts = parts.into_iter();
    let name = parts.next()?.rsplit('.').next()?.trim().to_uppercase();
    let params: Vec<(String, String)> = parts
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (k.trim().to_uppercase(), v.trim_matches('"').to_owned()),
            None => (String::new(), p.to_owned()),
        })
        .collect();
    let mut value = line[colon + 1..].to_owned();
    let is_quoted = |(_, v): &(String, String)| v.eq_ignore_ascii_case("QUOTED-PRINTABLE");
    if params.iter().any(is_quoted) {
        value = unquote(&value).replace("\r\n", "\\n").replace('\n', "\\n");
    }
    Some(Line { name, params, value })
}

/// "=CE=9C" → "Μ".
fn unquote(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let code = (b[i] == b'=').then(|| b.get(i + 1..i + 3)).flatten();
        match code.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Every block of this kind ("VCARD", "VEVENT"): its lines, and its text as
/// it was. What is in a block inside it (an alarm in an event) is only in
/// the text.
pub fn blocks(text: &str, kind: &str) -> Vec<(Vec<Line>, String)> {
    let mut out = Vec::new();
    let mut open: Option<(Vec<Line>, String)> = None;
    let mut inner = 0;
    for raw in unfold(text) {
        let Some(line) = parse(&raw) else { continue };
        let is = |what: &str| line.name == what && line.value.trim().eq_ignore_ascii_case(kind);
        if is("BEGIN") {
            open = Some((Vec::new(), format!("{raw}\n")));
            inner = 0;
            continue;
        }
        let Some((lines, whole)) = open.as_mut() else { continue };
        // An old phone's line is kept as text: folded, its codes would break.
        let old = line.params.iter().any(|(_, v)| v.eq_ignore_ascii_case("QUOTED-PRINTABLE"));
        whole.push_str(if old { "" } else { &raw });
        if old {
            whole.push_str(&line.name);
            for (k, v) in
                line.params.iter().filter(|(k, v)| k != "CHARSET" && !v.eq_ignore_ascii_case("QUOTED-PRINTABLE"))
            {
                whole.push_str(&if k.is_empty() { format!(";{v}") } else { format!(";{k}={v}") });
            }
            whole.push(':');
            whole.push_str(&line.value);
        }
        whole.push('\n');
        if is("END") {
            out.extend(open.take());
        } else if line.name == "BEGIN" {
            inner += 1;
        } else if line.name == "END" {
            inner -= 1;
        } else if inner == 0 {
            lines.push(line);
        }
    }
    out
}

/// A value as people read it.
pub fn plain(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(c) => out.push(c),
                None => {}
            },
            c => out.push(c),
        }
    }
    out.trim().to_owned()
}

/// "Papadopoulou;Maria;;;" → its parts.
pub fn parts(value: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut escaped = false;
    for c in value.chars() {
        if c == ';' && !escaped {
            out.push(String::new());
        } else if let Some(last) = out.last_mut() {
            last.push(c);
        }
        escaped = c == '\\' && !escaped;
    }
    out.iter().map(|p| plain(p)).collect()
}

/// The other way round from [`plain`]. Nothing in it can start a new line.
pub fn escaped(text: &str) -> String {
    let mut out = String::new();
    for c in text.trim().chars() {
        match c {
            '\\' | ';' | ',' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Lines as they go into a file: folded at 75 bytes, between letters.
pub fn folded(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let mut width = 0;
        for c in line.chars() {
            if width + c.len_utf8() > 74 {
                out.push_str("\r\n ");
                width = 1;
            }
            out.push(c);
            width += c.len_utf8();
        }
        out.push_str("\r\n");
    }
    out
}

/// A file name for this id, the same each time it comes in.
pub fn file_name(uid: &str, ending: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in uid.bytes() {
        hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    let words: String = uid.chars().filter(char::is_ascii_alphanumeric).take(40).collect();
    format!("{words}-{hash:016x}.{ending}")
}

/// An id nothing else has.
pub fn new_id() -> Result<String> {
    let id = std::fs::read_to_string("/proc/sys/kernel/random/uuid").context("no random numbers")?;
    Ok(id.trim().to_owned())
}

/// The folder with one file for each; only the person can read it.
#[derive(Debug)]
pub struct Shelf {
    pub dir: PathBuf,
    pub ending: &'static str,
}

impl Shelf {
    /// Each file and what is in it, in the order of their names.
    pub fn all(&self) -> Vec<(PathBuf, String)> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == self.ending))
            .collect();
        files.sort();
        files.into_iter().filter_map(|p| std::fs::read_to_string(&p).ok().map(|t| (p, t))).collect()
    }

    /// In one step, so a stop in the middle leaves the old one.
    pub fn put(&self, path: &Path, text: &str) -> Result<()> {
        self.write(path, text, true)
    }

    /// One of thousands from a file the person still has. Waiting for the
    /// disk after each took most of a minute; bringing them in again after a
    /// power cut mends all.
    pub fn put_many(&self, path: &Path, text: &str) -> Result<()> {
        self.write(path, text, false)
    }

    fn write(&self, path: &Path, text: &str, wait: bool) -> Result<()> {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.dir)?;
        let new = path.with_extension("new");
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new)?;
        f.write_all(folded(text).as_bytes())?;
        if wait {
            f.sync_all()?;
        }
        std::fs::rename(&new, path).with_context(|| format!("saving {}", path.display()))
    }

    /// Into the Trash under a name the person knows. Put back from there, it
    /// is in this folder again, and counts again.
    pub fn trash(&self, path: &Path, name: &str, trash: &Path) -> Result<()> {
        let name: String = name.chars().filter(|c| !c.is_control() && *c != '/').take(60).collect();
        let named = self.dir.join(format!("{}.{}", name.trim_start_matches('.').trim(), self.ending));
        let from = if named.symlink_metadata().is_err() && std::fs::rename(path, &named).is_ok() {
            named.as_path()
        } else {
            path
        };
        move_to_trash(trash, from).context("it could not go to the Trash")?;
        Ok(())
    }

    /// The name of its file: which one is meant when two are called the same.
    pub fn id(path: &Path) -> &str {
        path.file_stem().and_then(|s| s.to_str()).unwrap_or_default()
    }

    pub fn path(&self, uid: &str) -> PathBuf {
        self.dir.join(file_name(uid, self.ending))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_read_however_they_were_written() {
        let text = "BEGIN:VCARD\r\nitem1.TEL;TYPE=\"CELL,VOICE\":+30 69\r\n 4\r\nTEL;HOME:21\r\n\
                    FN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=CE=9C=CE=B1=\r\n=CF=81\r\nEND:VCARD\r\n";
        let all = blocks(text, "VCARD");
        let lines = &all[0].0;
        assert_eq!((lines[0].name.as_str(), lines[0].value.as_str()), ("TEL", "+30 694"));
        assert_eq!(lines[0].types(), ["cell", "voice"]);
        assert_eq!(lines[1].types(), ["home"]);
        assert_eq!(lines[2].value, "Μαρ");
    }

    #[test]
    fn a_block_inside_another_is_kept_and_not_mixed_in() {
        let text = "BEGIN:VEVENT\nSUMMARY:Lunch\nBEGIN:VALARM\nSUMMARY:Alarm\nEND:VALARM\nEND:VEVENT\nBEGIN:VEVENT\n";
        let all = blocks(text, "VEVENT");
        assert_eq!(all.len(), 1, "one without an end is no event");
        assert_eq!(all[0].0.len(), 1);
        assert!(all[0].1.contains("SUMMARY:Alarm\n"));
    }

    #[test]
    fn what_a_person_writes_comes_back_and_starts_no_line() {
        let text = "Μαρία, home; a\\b\nEND:VCARD\r";
        assert!(!escaped(text).contains('\n'));
        assert_eq!(plain(&escaped(text)), text.trim());
        assert_eq!(parts("Pap\\;a;Maria;;"), ["Pap;a", "Maria", "", ""]);
        let long = format!("NOTE:{}", "ωμέγα ".repeat(60));
        let file = folded(&long);
        assert!(file.split("\r\n").all(|l| l.len() <= 75));
        assert_eq!(unfold(&file), [long]);
    }

    #[test]
    fn a_file_name_cannot_lead_elsewhere() {
        let a = file_name("../../.ssh/id", "vcf");
        assert!(!a.contains('/') && a.starts_with("sshid-"), "{a}");
        assert_ne!(a, file_name("ssh/id", "vcf"));
    }
}
