//! `iliada-control library <what> …`: the person's photos, music and videos,
//! for Homer (nix/intents/photos.toml, player.toml). "Play Waterloo" finds
//! the song and starts it; nothing is looked for on the screen.
//!
//! The same files as in [`crate::files`]: in the home folder, none hidden.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Datelike, Local, NaiveDate};

use crate::files::{Files, NAMES, fold};

const PICTURES: [&str; 13] =
    ["jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "avif", "jxl", "bmp", "tif", "tiff", "svg"];
const SOUNDS: [&str; 11] = ["mp3", "m4a", "m4b", "flac", "ogg", "opus", "oga", "wav", "aac", "wma", "aiff"];
const VIDEOS: [&str; 10] = ["mp4", "mkv", "webm", "avi", "mov", "m4v", "mpg", "mpeg", "wmv", "ogv"];
/// What COSMIC can show as a wallpaper.
const WALLPAPERS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

/// "Waterloo by ABBA": these say nothing about the name.
const SMALL: [&str; 18] = [
    "a", "an", "the", "by", "from", "of", "my", "song", "movie", "film", "video", "του", "τησ", "των", "απο", "το",
    "τη", "την",
];

fn is_one_of(path: &Path, endings: &[&str]) -> bool {
    path.extension().is_some_and(|e| endings.contains(&e.to_string_lossy().to_ascii_lowercase().as_str()))
}

fn words(text: &str) -> Vec<String> {
    fold(text).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// `said` is in a name: as a word of it, or the start of one ("water" for
/// "Waterloo"), but not the middle ("art" is not in "Heart").
fn in_name(said: &str, name: &[String]) -> bool {
    name.iter().any(|n| n == said || (said.chars().count() >= 4 && n.starts_with(said)))
}

/// The day a photo was taken: cameras and phones write it in the name
/// (IMG_20251224_101500.jpg, 2025-12-24 10.15.00.png). Copying a photo
/// changes the date of the file, not its name.
fn day_in_name(name: &str) -> Option<NaiveDate> {
    let digits: Vec<(usize, char)> = name.char_indices().filter(|(_, c)| c.is_ascii_digit()).collect();
    let bytes = name.as_bytes();
    digits.iter().find_map(|&(i, _)| {
        if i > 0 && bytes[i - 1].is_ascii_digit() {
            return None;
        }
        let rest = &name[i..];
        let run = rest.bytes().take_while(u8::is_ascii_digit).count();
        let day = match run {
            8 => NaiveDate::parse_from_str(&rest[..8], "%Y%m%d").ok(),
            4 => rest.get(..10).and_then(|d| NaiveDate::parse_from_str(&d.replace('_', "-"), "%Y-%m-%d").ok()),
            _ => None,
        }?;
        (1990..2100).contains(&day.year()).then_some(day)
    })
}

/// Files and what this computer calls "open".
#[derive(Debug)]
pub struct Library<'a> {
    pub files: &'a Files,
    /// COSMIC's settings of this person (`~/.config/cosmic`).
    pub config: PathBuf,
    /// Opens a file in the person's app for it.
    pub open: fn(&Path) -> Result<()>,
    /// Plays a file, instead of what plays now.
    pub play: fn(&Path) -> Result<()>,
}

impl Library<'_> {
    pub fn run(&self, args: &[String]) -> Result<String> {
        let all: Vec<&str> = args.iter().map(String::as_str).collect();
        match all.as_slice() {
            ["photos", rest @ ..] => self.photos(rest),
            ["show", which] => {
                let photo = self.photo(which)?;
                (self.open)(&photo)?;
                Ok(format!("Opened {}", self.files.short(&photo)))
            }
            ["play", what] => {
                let file = self.playable(what)?;
                (self.play)(&file)?;
                Ok(format!("Playing {}", self.files.short(&file)))
            }
            ["wallpaper", which] => {
                let photo = self.photo(which)?;
                ensure!(is_one_of(&photo, &WALLPAPERS), "a wallpaper is a JPEG, PNG or WebP picture");
                let entry = iliada_types::cosmic::wallpaper_entry(&photo);
                iliada_types::cosmic::write_key(&self.config, "com.system76.CosmicBackground", 1, "all", &entry)?;
                // It may have been another one for each screen.
                iliada_types::cosmic::write_key(
                    &self.config,
                    "com.system76.CosmicBackground",
                    1,
                    "same-on-all",
                    "true",
                )?;
                Ok(format!("{} is the wallpaper now.", self.files.short(&photo)))
            }
            _ => bail!(
                "usage: iliada-control library photos [words] [from=<day>] [until=<day>] | show <photo> | play <name> \
                 | wallpaper <photo>"
            ),
        }
    }

    /// The pictures with these words, the newest first, with their days.
    fn pictures(&self, said: &[String]) -> Vec<(NaiveDate, PathBuf)> {
        let mut found = Vec::new();
        self.files.walk(|path, name, dir| {
            if dir || !is_one_of(path, &PICTURES) {
                return;
            }
            let short = words(&self.files.short(path));
            if said.iter().all(|w| in_name(w, &short)) {
                let changed =
                    path.metadata().and_then(|m| m.modified()).map(|t| DateTime::<Local>::from(t).date_naive());
                found.push((day_in_name(name).or(changed.ok()).unwrap_or_default(), path.to_path_buf()));
            }
        });
        found.sort_by(|a, b| b.cmp(a));
        found
    }

    fn photos(&self, args: &[&str]) -> Result<String> {
        let (mut from, mut until, mut said) = (NaiveDate::MIN, NaiveDate::MAX, Vec::new());
        for a in args {
            let day = |d: &str| {
                d.parse::<NaiveDate>().ok().with_context(|| format!("write the day like 2025-12-24, not {d}"))
            };
            if let Some(d) = a.strip_prefix("from=") {
                from = day(d)?;
            } else if let Some(d) = a.strip_prefix("until=") {
                until = day(d)?;
            } else {
                said.extend(words(a));
            }
        }
        ensure!(from <= until, "it ends before it starts");
        let mut found = self.pictures(&said);
        found.retain(|(day, _)| (from..=until).contains(day));
        let total = found.len();
        let mut out: Vec<String> =
            found.iter().take(NAMES).map(|(day, p)| format!("{day} {}", self.files.short(p))).collect();
        if total > NAMES {
            out.push(format!("({total} in all, the newest shown)"));
        }
        Ok(if out.is_empty() { "There are no such photos.".into() } else { out.join("\n") })
    }

    /// A picture by where it is, or the newest one with these words.
    fn photo(&self, which: &str) -> Result<PathBuf> {
        if let Ok(path) = self.files.there(which) {
            ensure!(path.is_file() && is_one_of(&path, &PICTURES), "{which} is not a picture");
            return Ok(path);
        }
        let said = words(which);
        ensure!(!said.is_empty(), "say which picture");
        let newest = self.pictures(&said).into_iter().next();
        newest.map(|(_, p)| p).with_context(|| format!("there is no picture called {which}"))
    }

    /// The song or video that is meant: the one whose own name says the most
    /// of it and the least else. A name of a folder (an album) is its first.
    fn playable(&self, what: &str) -> Result<PathBuf> {
        if let Ok(path) = self.files.there(what)
            && path.is_file()
        {
            ensure!(is_one_of(&path, &SOUNDS) || is_one_of(&path, &VIDEOS), "{what} is no music and no video");
            return Ok(path);
        }
        let all = words(what);
        let said: Vec<&String> = all.iter().filter(|w| !SMALL.contains(&w.as_str())).collect();
        // "The The": then they are the name.
        let said = if said.is_empty() { all.iter().collect() } else { said };
        ensure!(!said.is_empty(), "say what to play");
        let mut found = Vec::new();
        self.files.walk(|path, _, dir| {
            if dir || !(is_one_of(path, &SOUNDS) || is_one_of(path, &VIDEOS)) {
                return;
            }
            let whole = words(&self.files.short(path));
            if said.iter().all(|w| in_name(w, &whole)) {
                let own = words(&path.file_stem().unwrap_or_default().to_string_lossy());
                let named = said.iter().filter(|w| in_name(w, &own)).count();
                let rest = if named == 0 { 0 } else { own.len() };
                found.push((std::cmp::Reverse(named), rest, path.to_path_buf()));
            }
        });
        found.sort();
        found.into_iter().next().map(|f| f.2).with_context(|| format!("no music and no video here is called {what}"))
    }
}

fn said(program: &str, args: &[&std::ffi::OsStr]) -> Option<String> {
    let out = std::process::Command::new(program).args(args).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// The desktop entry of the person's app for this file.
fn app_for(path: &Path) -> Result<String> {
    let kind = said("xdg-mime", &["query".as_ref(), "filetype".as_ref(), path.as_os_str()]).unwrap_or_default();
    let app = said("xdg-mime", &["query".as_ref(), "default".as_ref(), kind.as_ref()]).unwrap_or_default();
    ensure!(!app.is_empty(), "no app here opens {} files", if kind.is_empty() { "such" } else { &kind });
    Ok(app)
}

/// With the person's app for it, which stays open after this ends.
pub fn open(path: &Path) -> Result<()> {
    use std::os::unix::process::CommandExt;
    app_for(path)?; // xdg-open tells nobody.
    let mut c = std::process::Command::new("xdg-open");
    c.arg(path).process_group(0);
    for io in [std::process::Command::stdin, std::process::Command::stdout, std::process::Command::stderr] {
        io(&mut c, std::process::Stdio::null());
    }
    c.spawn().context("it could not be opened")?;
    Ok(())
}

const PLAYER: &str = "com.system76.CosmicPlayer";

/// The open player that takes another file, if it is the person's app for
/// it: a second window would play over the first.
fn open_player<'a>(players: &'a str, default: &str) -> Option<&'a str> {
    let ours = default.trim_end_matches(".desktop") == PLAYER;
    let name = |p: &str| p.trim_start_matches("org.mpris.MediaPlayer2.").starts_with("cosmic-player.");
    players.lines().map(str::trim).find(|p| ours && name(p))
}

/// Like [`said`], for programs that may have to wait for another one.
fn said_soon(program: &str, args: &[&std::ffi::OsStr]) -> Option<String> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child =
        std::process::Command::new(program).args(args).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let until = Instant::now() + Duration::from_secs(2);
    let ended = loop {
        match child.try_wait().ok()? {
            Some(status) => break status,
            None if Instant::now() < until => std::thread::sleep(Duration::from_millis(10)),
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let mut text = String::new();
    child.stdout.take()?.read_to_string(&mut text).ok()?;
    ended.success().then(|| text.trim().to_owned())
}

/// Our player.
#[derive(Debug, Clone, PartialEq)]
enum Player {
    Closed,
    /// It is there, but answers nobody yet: on a slow computer for many
    /// seconds.
    Starting,
    Ready(String),
}

/// Where it is noted what is to be played, and when a player was opened.
fn notes() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from)
}

const NEXT: &str = "iliada-play-next";
const OPENED: &str = "iliada-player-opened";

fn player_now() -> Player {
    let names = said_soon("playerctl", &["-l".as_ref()]).unwrap_or_default();
    if let Some(name) = open_player(&names, PLAYER) {
        let answers = said_soon("playerctl", &["-p".as_ref(), name.as_ref(), "status".as_ref()]).is_some();
        return if answers { Player::Ready(name.to_owned()) } else { Player::Starting };
    }
    // Opened a moment ago, and no program yet.
    let new = std::fs::metadata(notes().join(OPENED)).and_then(|m| m.modified()).ok();
    let new = new.and_then(|t| t.elapsed().ok()).is_some_and(|t| t < Duration::from_secs(10));
    let mine = std::fs::metadata("/proc/self").map(|m| std::os::unix::fs::MetadataExt::uid(&m)).ok();
    let runs = std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|p| {
        p.metadata().map(|m| std::os::unix::fs::MetadataExt::uid(&m)).ok() == mine
            && std::fs::read_to_string(p.path().join("comm")).is_ok_and(|c| c.contains("cosmic-player"))
    });
    if new || runs { Player::Starting } else { Player::Closed }
}

/// Plays it there, instead of what plays now.
fn hand_over(player: &str, path: &Path) -> bool {
    let done = said_soon("playerctl", &["-p".as_ref(), player.as_ref(), "open".as_ref(), path.as_os_str()]).is_some();
    if done {
        iliada_search::proto::focus_app(PLAYER);
    }
    done
}

fn open_new(path: &Path) -> Result<()> {
    let _ = std::fs::write(notes().join(OPENED), "");
    open(path)
}

/// Notes what is to be played once the player answers. The last one counts.
fn note_next(dir: &Path, path: &Path) -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let new = dir.join(format!("{NEXT}.{}", std::process::id()));
    std::fs::write(&new, path.as_os_str().as_bytes())?;
    std::fs::rename(&new, dir.join(NEXT)).context("it could not be noted")
}

/// Takes the note: nobody else plays it then.
fn take_next(dir: &Path) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mine = dir.join(format!("{NEXT}.{}", std::process::id()));
    std::fs::rename(dir.join(NEXT), &mine).ok()?;
    let path = std::fs::read(&mine).ok()?;
    let _ = std::fs::remove_file(&mine);
    Some(std::ffi::OsString::from_vec(path).into())
}

/// Waits for the player and plays what was asked for last.
fn wait_and_play(
    dir: &Path,
    tries: usize,
    mut player: impl FnMut() -> Player,
    mut play: impl FnMut(Option<&str>, &Path),
) {
    for _ in 0..tries {
        if !dir.join(NEXT).exists() {
            return; // Another one did it.
        }
        let name = match player() {
            Player::Starting => continue,
            Player::Ready(name) => Some(name),
            // Closed before it was ready.
            Player::Closed => None,
        };
        if let Some(path) = take_next(dir) {
            play(name.as_deref(), &path);
        }
        return;
    }
    // It never answered: nothing starts to play much later.
    take_next(dir);
}

/// `library play-next`, started by [`play`] on its own.
pub fn play_next() {
    let player = || {
        std::thread::sleep(Duration::from_millis(300));
        player_now()
    };
    wait_and_play(&notes(), 200, player, |name, path| {
        if !name.is_some_and(|n| hand_over(n, path)) {
            let _ = open_new(path);
        }
    });
}

/// In the open player, or else in the person's app for it.
pub fn play(path: &Path) -> Result<()> {
    let app = app_for(path)?;
    // Not two songs at once, whatever plays the other.
    said_soon("playerctl", &["-a".as_ref(), "pause".as_ref()]);
    if app.trim_end_matches(".desktop") != PLAYER {
        return open(path);
    }
    match player_now() {
        Player::Ready(name) if hand_over(&name, path) => Ok(()),
        Player::Closed => open_new(path),
        // A second window would play over the first.
        _ => {
            use std::os::unix::process::CommandExt;
            use std::process::Stdio;
            note_next(&notes(), path)?;
            let mut c = std::process::Command::new(std::env::current_exe()?);
            c.args(["library", "play-next"]).process_group(0);
            c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            c.spawn().context("it could not be played")?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(tempfile::TempDir, Files);

    fn home(files: &[&str]) -> Home {
        let t = tempfile::tempdir().unwrap();
        for f in files {
            let f = t.path().join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "x").unwrap();
        }
        let f = Files::new(t.path(), &t.path().join(".local/share/Trash")).unwrap();
        Home(t, f)
    }

    impl Home {
        fn go(&self, args: &[&str]) -> Result<String> {
            let l = Library {
                files: &self.1,
                config: self.0.path().join(".config/cosmic"),
                open: |_| Ok(()),
                play: |_| Ok(()),
            };
            l.run(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
        }
    }

    #[test]
    fn what_is_meant_is_played() {
        let h = home(&[
            "Music/ABBA/Gold/01 Dancing Queen.mp3",
            "Music/ABBA/Gold/02 Waterloo.mp3",
            "Music/ABBA/Gold/03 Waterloo (Live at Wembley).mp3",
            "Music/Χατζιδάκις/Μάνος.ogg",
            "Videos/Heart of Stone.mkv",
            "Documents/Waterloo.pdf",
            ".cache/Waterloo.mp3",
        ]);
        for (said, file) in [
            ("waterloo", "Music/ABBA/Gold/02 Waterloo.mp3"),
            ("Waterloo by ABBA", "Music/ABBA/Gold/02 Waterloo.mp3"),
            ("waterloo live", "Music/ABBA/Gold/03 Waterloo (Live at Wembley).mp3"),
            ("abba", "Music/ABBA/Gold/01 Dancing Queen.mp3"),
            ("μανος του Χατζιδακις", "Music/Χατζιδάκις/Μάνος.ogg"),
            ("the movie heart of stone", "Videos/Heart of Stone.mkv"),
            ("~/Videos/Heart of Stone.mkv", "Videos/Heart of Stone.mkv"),
        ] {
            assert_eq!(h.go(&["play", said]).unwrap(), format!("Playing ~/{file}"), "{said}");
        }
        for said in
            ["art", "waterloo on youtube", "something relaxing", "", "Documents/Waterloo.pdf", ".cache/Waterloo.mp3"]
        {
            assert!(h.go(&["play", said]).is_err(), "{said}");
        }
    }

    #[test]
    fn another_song_goes_to_the_open_player() {
        let players = "chromium.instance12\ncosmic-player.pid7902\n";
        let ours = "com.system76.CosmicPlayer.desktop";
        assert_eq!(open_player(players, ours), Some("cosmic-player.pid7902"));
        assert_eq!(open_player(players, "vlc.desktop"), None, "another app is chosen for it");
        let long = "org.mpris.MediaPlayer2.cosmic-player.pid7902";
        assert_eq!(open_player(long, ours), Some(long), "as playerctl lists it here");
        assert_eq!(open_player("chromium.instance12\n", ours), None);
        assert_eq!(open_player("", ours), None);
    }

    /// Asked for a second and a third song while the player starts: one
    /// player, and the third song.
    #[test]
    fn a_player_that_starts_gets_the_last_song_once() {
        let t = tempfile::tempdir().unwrap();
        let mut played = Vec::new();
        note_next(t.path(), Path::new("/m/one.mp3")).unwrap();
        note_next(t.path(), Path::new("/m/δύο.mp3")).unwrap();
        let mut answers = vec![Player::Ready("cosmic-player.pid1".into()), Player::Starting, Player::Starting];
        wait_and_play(t.path(), 9, || answers.pop().unwrap(), |n, p| played.push((n.is_some(), p.to_path_buf())));
        // The one that waited for the first song has nothing left to do.
        wait_and_play(t.path(), 9, || panic!("nothing to wait for"), |_, _| panic!("played twice"));
        assert_eq!(played, [(true, PathBuf::from("/m/δύο.mp3"))]);

        note_next(t.path(), Path::new("/m/one.mp3")).unwrap();
        played.clear();
        wait_and_play(t.path(), 9, || Player::Closed, |n, p| played.push((n.is_some(), p.to_path_buf())));
        assert_eq!(played, [(false, PathBuf::from("/m/one.mp3"))], "it was closed: a new one opens");

        note_next(t.path(), Path::new("/m/one.mp3")).unwrap();
        wait_and_play(t.path(), 3, || Player::Starting, |_, _| panic!("it never answered"));
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 0, "nothing is left to play later");
    }

    #[test]
    fn a_program_that_hangs_is_not_waited_for() {
        let t = Instant::now();
        assert_eq!(said_soon("sleep", &["20".as_ref()]), None);
        assert!(t.elapsed() < Duration::from_secs(10));
        assert_eq!(said_soon("echo", &["hi".as_ref()]).as_deref(), Some("hi"));
        assert_eq!(said_soon("false", &[]), None);
    }

    #[test]
    fn photos_are_found_by_name_and_day() {
        let h = home(&[
            "Pictures/IMG_20251224_101500.jpg",
            "Pictures/Crete/2025-08-01 beach.png",
            "Pictures/Crete/2025_08_02.jpg",
            "Pictures/notes.txt",
        ]);
        let crete = "2025-08-02 ~/Pictures/Crete/2025_08_02.jpg\n2025-08-01 ~/Pictures/Crete/2025-08-01 beach.png";
        assert_eq!(h.go(&["photos", "crete"]).unwrap(), crete);
        assert_eq!(h.go(&["photos", "from=2025-08-01", "until=2025-08-31"]).unwrap(), crete);
        assert_eq!(h.go(&["photos", "from=2025-12-24"]).unwrap(), "2025-12-24 ~/Pictures/IMG_20251224_101500.jpg");
        assert_eq!(h.go(&["photos", "paris"]).unwrap(), "There are no such photos.");
        assert!(h.go(&["photos", "from=yesterday"]).is_err());
        assert_eq!(h.go(&["show", "crete"]).unwrap(), "Opened ~/Pictures/Crete/2025_08_02.jpg");
        assert!(h.go(&["show", "Pictures/notes.txt"]).is_err());
        assert_eq!(day_in_name("Screenshot 12345678.png"), None);
        assert_eq!(day_in_name("99999999999999.png"), None);
    }

    #[test]
    fn a_picture_becomes_the_wallpaper() {
        let h = home(&["Pictures/Crete/beach.png", "Pictures/drawing.svg"]);
        assert_eq!(h.go(&["wallpaper", "beach"]).unwrap(), "~/Pictures/Crete/beach.png is the wallpaper now.");
        let key = |k: &str| {
            std::fs::read_to_string(h.0.path().join(".config/cosmic/com.system76.CosmicBackground/v1").join(k)).unwrap()
        };
        assert!(key("all").contains("Pictures/Crete/beach.png"));
        assert_eq!(key("same-on-all"), "true");
        assert!(h.go(&["wallpaper", "drawing"]).is_err(), "COSMIC cannot show it");
    }
}
