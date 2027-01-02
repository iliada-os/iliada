//! `iliada-run` itself, with programs that stand in for the sandbox and for
//! the window that says an app closed.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use iliada_sandbox::HostIsolationConfig;

fn program(at: &Path, script: &str) {
    std::fs::write(at, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Starts an app whose sandbox ends with `code`; what the window was told,
/// if there was one.
fn window_after(code: i32, info: &str, extension: bool) -> Option<String> {
    told_after(code, info, extension, None)
}

/// One Wayland message: the object, the event's number and its arguments.
fn message(object: u32, event: u32, args: &[u8]) -> Vec<u8> {
    let size = u32::try_from(8 + args.len()).unwrap();
    [&object.to_ne_bytes()[..], &(size << 16 | event).to_ne_bytes()[..], args].concat()
}

/// A Wayland string: its length with the closing zero, padded to four bytes.
fn string(text: &str) -> Vec<u8> {
    let mut out = u32::try_from(text.len() + 1).unwrap().to_ne_bytes().to_vec();
    out.extend(text.as_bytes());
    out.push(0);
    out.resize(out.len().next_multiple_of(4), 0);
    out
}

/// A display that only lists windows: one that goes by `app_id` opens once
/// the file `opened` exists.
fn display(at: &Path, opened: &Path, app_id: &str) {
    let listener = UnixListener::bind(at).unwrap();
    let (opened, app_id) = (opened.to_owned(), app_id.to_owned());
    std::thread::spawn(move || {
        for client in listener.incoming().flatten() {
            let (opened, app_id) = (opened.clone(), app_id.clone());
            std::thread::spawn(move || serve(client, &opened, &app_id));
        }
    });
}

fn serve(mut client: UnixStream, opened: &Path, app_id: &str) {
    client.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
    let (mut got, mut registry, mut list, mut sent) = (Vec::new(), 0, None, false);
    loop {
        let mut buffer = [0; 4096];
        match client.read(&mut buffer) {
            Ok(0) => return,
            Ok(n) => got.extend(&buffer[..n]),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return,
        }
        let word = |b: &[u8], at: usize| u32::from_ne_bytes(b[at..at + 4].try_into().unwrap());
        let mut out = Vec::new();
        while got.len() >= 8 && got.len() >= (word(&got, 4) >> 16) as usize {
            let m: Vec<u8> = got.drain(..(word(&got, 4) >> 16) as usize).collect();
            let last = word(&m, m.len() - 4);
            match (word(&m, 0), word(&m, 4) & 0xffff) {
                // wl_display.sync: done, and its number is free again.
                (1, 0) => {
                    out.extend(message(last, 0, &0u32.to_ne_bytes()));
                    out.extend(message(1, 1, &last.to_ne_bytes()));
                }
                // wl_display.get_registry: the list of windows is all it has.
                (1, 1) => {
                    registry = last;
                    let global =
                        [&1u32.to_ne_bytes()[..], &string("ext_foreign_toplevel_list_v1"), &1u32.to_ne_bytes()];
                    out.extend(message(registry, 0, &global.concat()));
                }
                (object, 0) if object == registry => list = Some(last),
                _ => {}
            }
        }
        if let Some(list) = list
            && !sent
            && opened.exists()
        {
            let window = 0xff00_0000u32;
            out.extend(message(list, 0, &window.to_ne_bytes()));
            out.extend(message(window, 3, &string(app_id)));
            out.extend(message(window, 1, &[]));
            sent = true;
        }
        if client.write_all(&out).is_err() {
            return;
        }
    }
}

/// The same, with a window that goes by `shows` open for a moment.
fn told_after(code: i32, info: &str, extension: bool, shows: Option<&str>) -> Option<String> {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    let contents = dir.join("Test.app/Contents");
    for d in ["Executables", "Libraries", "Resources", "Root/usr/bin"] {
        std::fs::create_dir_all(contents.join(d)).unwrap();
    }
    program(&contents.join("Executables/test"), "exit 0");
    program(&contents.join("Root/usr/bin/test"), "exit 0");
    let base = "id = \"org.example.test\"\nname = \"Test\"\nversion = \"1\"\nexecutable = \"test\"\nentry = \"usr/bin/test\"\nruntime = \"iliada-base-1\"\nisolation = \"namespace\"\n";
    std::fs::write(contents.join("Info.toml"), format!("{base}{info}")).unwrap();
    std::fs::write(contents.join("Permissions.toml"), "").unwrap();

    let bin = dir.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let told = dir.join("told");
    // Moved in place, so it is never read half written.
    let say = format!("echo \"$@\" > {0}.new; mv {0}.new {0}", told.display());
    program(&bin.join("iliada-prompt"), &say);
    let opened = dir.join("opened");
    let open = if shows.is_some() { format!("touch {}; sleep 1; ", opened.display()) } else { String::new() };
    program(&bin.join("bwrap"), &format!("{open}exit {code}"));
    let host = HostIsolationConfig { bwrap: bin.join("bwrap"), ..HostIsolationConfig::example() };
    std::fs::write(dir.join("isolation.json"), serde_json::to_string(&host).unwrap()).unwrap();
    match shows {
        Some(app_id) => display(&dir.join("display"), &opened, app_id),
        None => std::fs::write(dir.join("display"), "").unwrap(),
    }

    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_iliada-run"));
    cmd.arg("--config").arg(dir.join("isolation.json"));
    if extension {
        cmd.arg("--search-extension");
    }
    let out = cmd
        .arg(dir.join("Test.app"))
        .env("PATH", path)
        .env("HOME", dir)
        .env("XDG_RUNTIME_DIR", dir)
        .env("WAYLAND_DISPLAY", dir.join("display"))
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    // It really got as far as the sandbox.
    assert_eq!(out.status.code(), Some(code), "{}", String::from_utf8_lossy(&out.stderr));
    // The window outlives the launcher, so give it a moment.
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(if code == 0 { 1 } else { 3 }) {
        if let Ok(text) = std::fs::read_to_string(&told) {
            return Some(text);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

const WITH_WINDOWS: &str = "categories = [\"Utility\"]\n";

#[test]
fn an_app_that_closes_at_once_says_so_in_a_window() {
    let told = window_after(1, WITH_WINDOWS, false).expect("a window");
    assert!(told.contains("--app Test") && told.contains(iliada_bundle::CLOSED_AT_ONCE), "{told}");
}

/// Google Chrome ends with 1 when the person closes its terms.
#[test]
fn an_app_that_showed_a_window_did_open() {
    assert_eq!(told_after(1, WITH_WINDOWS, false, Some("org.example.test")), None);
    assert_eq!(told_after(1, WITH_WINDOWS, false, Some("")), None, "its window has no name");
}

#[test]
fn another_apps_window_does_not_count() {
    assert!(told_after(1, WITH_WINDOWS, false, Some("org.example.other")).is_some());
}

#[test]
fn an_app_that_ends_well_opens_no_window() {
    assert_eq!(window_after(0, WITH_WINDOWS, false), None);
}

#[test]
fn a_command_line_tool_that_fails_opens_no_window() {
    assert_eq!(window_after(1, "", false), None);
}

/// One runs at every key typed in Search.
#[test]
fn a_search_extension_that_fails_opens_no_window() {
    let info = format!("{WITH_WINDOWS}[search]\nkeyword = \"ts\"\ntitle = \"Test\"\n");
    assert_eq!(window_after(1, &info, true), None);
}
