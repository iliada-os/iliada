//! `iliada-run` itself, with programs that stand in for the sandbox and for
//! the window that says an app closed.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::os::unix::fs::PermissionsExt;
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
    program(&bin.join("bwrap"), &format!("exit {code}"));
    let host = HostIsolationConfig { bwrap: bin.join("bwrap"), ..HostIsolationConfig::example() };
    std::fs::write(dir.join("isolation.json"), serde_json::to_string(&host).unwrap()).unwrap();
    std::fs::write(dir.join("display"), "").unwrap();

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
