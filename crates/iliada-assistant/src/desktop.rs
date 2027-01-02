//! The everyday switches of the computer, as Homer's tools and `iliada do`:
//! Wi-Fi, Bluetooth, brightness, music, windows, locking and sleeping. Each
//! does its thing at once and answers with how things are now.

use anyhow::{Context, Result, bail, ensure};
use iliada_types::lang::either;
use iliada_types::say;
use iliada_types::web::SearchEngine;
use serde_json::{Value, json};

use crate::tools::{Tool, ask_search, start};

/// Homer's own windows are never the one meant by "this window".
const OWN: [&str; 1] = ["org.iliada.Assistant"];

fn tool(name: &'static str, description: &'static str, properties: Value, required: &[&str]) -> Tool {
    let schema = json!({ "type": "object", "properties": properties, "required": required });
    Tool { name, description, schema, acts: true, full_access: false }
}

pub fn tools() -> Vec<Tool> {
    let on = || json!({ "on": { "type": "boolean" } });
    vec![
        tool(
            "set_wifi",
            "Turn Wi-Fi on or off. Off, this computer may lose the internet, and you with it.",
            on(),
            &["on"],
        ),
        tool("set_bluetooth", "Turn Bluetooth on or off.", on(), &["on"]),
        tool(
            "set_brightness",
            "Set the screen's brightness (percent, 1 to 100), or change it by some points (10, -10).",
            json!({ "percent": { "type": "integer", "minimum": 1, "maximum": 100 },
                    "change": { "type": "integer", "minimum": -100, "maximum": 100 } }),
            &[],
        ),
        tool(
            "set_power_mode",
            "Choose between a longer battery life and more speed.",
            json!({ "mode": { "type": "string", "enum": ["power-saver", "balanced", "performance"] } }),
            &["mode"],
        ),
        tool(
            "media",
            "Play, pause or skip the music or video that is open.",
            json!({ "do": { "type": "string", "enum": ["play", "pause", "next", "previous"] } }),
            &["do"],
        ),
        tool(
            "set_search_engine",
            "Choose the site that web searches use from now on, for you and for Search.",
            json!({ "engine": { "type": "string", "enum": SearchEngine::ALL.map(SearchEngine::id) } }),
            &["engine"],
        ),
        tool(
            "change_window",
            "Minimize or maximize a window, make it fill the screen, or restore it to an ordinary window. Without \
             app, the window in front.",
            json!({ "do": { "type": "string", "enum": ["minimize", "maximize", "full_screen", "restore"] },
                    "app": { "type": "string" } }),
            &["do"],
        ),
        tool(
            "all_windows",
            "Minimize every open window, which shows the desktop, or close them all but your own. An app with \
             unsaved work asks the person first.",
            json!({ "do": { "type": "string", "enum": ["minimize", "close"] } }),
            &["do"],
        ),
        tool(
            "take_screenshot",
            "Take a picture of the screen for the person, saved in Pictures. With choose, they pick what is in it. \
             It is for them: you do not see it.",
            json!({ "choose": { "type": "boolean" } }),
            &[],
        ),
        tool(
            "session",
            "Lock the screen, put the computer to sleep, restart it, shut it down or log out. The person confirms \
             the last three on the screen.",
            json!({ "do": { "type": "string", "enum": ["lock", "sleep", "restart", "shut_down", "log_out"] } }),
            &["do"],
        ),
    ]
}

/// How one of these reads in an approval prompt.
pub fn describe(name: &str, input: &Value) -> Option<String> {
    let what = input["do"].as_str().unwrap_or("");
    let turn = |x: &str| match input["on"] == true {
        true => say!("Turn {x} on", "Ενεργοποίηση: {x}"),
        false => say!("Turn {x} off", "Απενεργοποίηση: {x}"),
    };
    Some(match name {
        "set_wifi" => turn("Wi-Fi"),
        "set_bluetooth" => turn(either("Bluetooth", "Μπλουτούθ")),
        "set_brightness" => match (input["percent"].as_i64(), input["change"].as_i64()) {
            (Some(p), _) => say!("Set the brightness to {p}%", "Φωτεινότητα στο {p}%"),
            (_, Some(c)) if c < 0 => either("Make the screen darker", "Πιο σκούρα οθόνη").into(),
            _ => either("Make the screen brighter", "Πιο φωτεινή οθόνη").into(),
        },
        "set_power_mode" => match input["mode"].as_str() {
            Some("power-saver") => either("Save battery", "Εξοικονόμηση μπαταρίας").into(),
            Some("performance") => either("Use full speed", "Πλήρης ταχύτητα").into(),
            _ => either("Balance speed and battery", "Ισορροπία ταχύτητας και μπαταρίας").into(),
        },
        "media" => match what {
            "pause" => either("Pause what is playing", "Παύση αναπαραγωγής").into(),
            "next" => either("Skip to the next one", "Επόμενο κομμάτι").into(),
            "previous" => either("Go back to the previous one", "Προηγούμενο κομμάτι").into(),
            _ => either("Play", "Αναπαραγωγή").into(),
        },
        "set_search_engine" => {
            let id = input["engine"].as_str().unwrap_or_default();
            say!(
                "Search the web with {}",
                "Αναζήτηση στο διαδίκτυο με: {}",
                SearchEngine::from_name(id).map_or(id, |e| e.name())
            )
        }
        "change_window" => {
            let app = input["app"]
                .as_str()
                .filter(|a| !a.is_empty())
                .unwrap_or(either("the window in front", "το μπροστινό παράθυρο"));
            match what {
                "minimize" => say!("Minimize {app}", "Ελαχιστοποίηση: {app}"),
                "maximize" => say!("Maximize {app}", "Μεγιστοποίηση: {app}"),
                "full_screen" => say!("Make {app} fill the screen", "Πλήρης οθόνη: {app}"),
                _ => say!("Restore {app} to an ordinary window", "Επαναφορά σε κανονικό παράθυρο: {app}"),
            }
        }
        "all_windows" => match what {
            "minimize" => either("Minimize every window", "Ελαχιστοποίηση όλων των παραθύρων").into(),
            _ => either("Close every window", "Κλείσιμο όλων των παραθύρων").into(),
        },
        "take_screenshot" => either("Take a screenshot", "Στιγμιότυπο οθόνης").into(),
        "session" => match what {
            "lock" => either("Lock the screen", "Κλείδωμα οθόνης").into(),
            "sleep" => either("Put the computer to sleep", "Αναστολή λειτουργίας του υπολογιστή").into(),
            "restart" => either("Restart the computer", "Επανεκκίνηση του υπολογιστή").into(),
            "shut_down" => either("Shut down the computer", "Τερματισμός του υπολογιστή").into(),
            _ => either("Log out", "Αποσύνδεση").into(),
        },
        _ => return None,
    })
}

/// A program's answer. Its own complaints stay out of the person's terminal.
async fn output(program: &str, args: &[&str]) -> Result<String> {
    let run =
        tokio::process::Command::new(program).args(args).stdin(std::process::Stdio::null()).kill_on_drop(true).output();
    let out = tokio::time::timeout(std::time::Duration::from_secs(5), run)
        .await
        .with_context(|| say!("{program} did not answer", "δεν απάντησε: {program}"))?
        .with_context(|| say!("{program} did not start", "δεν ξεκίνησε: {program}"))?;
    ensure!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Whether Wi-Fi is on (`None`: no Wi-Fi here), from `nmcli -t -f
/// TYPE,STATE,CONNECTION device` and `nmcli radio wifi`.
fn wifi_from(devices: &str, radio: &str) -> Option<Value> {
    let wifi: Vec<&str> = devices.lines().filter_map(|l| l.strip_prefix("wifi:")).collect();
    if wifi.is_empty() {
        return None;
    }
    if radio.trim() != "enabled" {
        return Some(json!("off"));
    }
    let network = wifi.iter().find_map(|l| l.strip_prefix("connected:"));
    Some(match network {
        // nmcli writes a colon in a name as "\:".
        Some(n) => json!({ "connected_to": n.replace("\\:", ":").replace("\\\\", "\\") }),
        None => json!("on, not connected"),
    })
}

async fn wifi() -> Option<Value> {
    let (devices, radio) = tokio::join!(
        output("nmcli", &["-t", "-f", "TYPE,STATE,CONNECTION", "device"]),
        output("nmcli", &["radio", "wifi"])
    );
    wifi_from(&devices.ok()?, &radio.ok()?)
}

fn has_bluetooth() -> bool {
    std::fs::read_dir("/sys/class/bluetooth").is_ok_and(|mut d| d.next().is_some())
}

async fn bluetooth() -> Option<bool> {
    if !has_bluetooth() {
        return None;
    }
    Some(output("bluetoothctl", &["show"]).await.ok()?.lines().any(|l| l.trim() == "Powered: yes"))
}

const DAEMON: [&str; 3] =
    ["com.system76.CosmicSettingsDaemon", "/com/system76/CosmicSettingsDaemon", "com.system76.CosmicSettingsDaemon"];

async fn daemon_number(property: &str) -> Option<i64> {
    let args = ["--user", "get-property", DAEMON[0], DAEMON[1], DAEMON[2], property];
    output("busctl", &args).await.ok()?.strip_prefix("i ")?.parse().ok()
}

/// The screen's brightness now and at most, in its own steps. `None`: it
/// cannot be changed from here (a desktop computer's screen).
async fn brightness_steps() -> Option<(i64, i64)> {
    let (now, most) = tokio::join!(daemon_number("DisplayBrightness"), daemon_number("MaxDisplayBrightness"));
    Some((now?, most?)).filter(|(now, most)| *now >= 0 && *most > 0)
}

fn percent_of((now, most): (i64, i64)) -> i64 {
    (now * 100 + most / 2) / most
}

/// The step for `percent`; never 0, which turns some screens off.
fn step_for(percent: i64, most: i64) -> i64 {
    ((percent.clamp(1, 100) * most + 50) / 100).max(1)
}

pub(crate) async fn media_now() -> Option<Value> {
    let format = "{{lc(status)}}\t{{title}}\t{{artist}}\t{{xesam:url}}";
    media_from(heard(&output("playerctl", &["-a", "metadata", "--format", format]).await.ok()?))
}

/// Of the players that are open, a line each, the one that plays, not one
/// that was paused earlier.
fn heard(players: &str) -> &str {
    players.lines().find(|l| l.starts_with("playing")).or_else(|| players.lines().next()).unwrap_or_default()
}

fn media_from(line: &str) -> Option<Value> {
    let mut parts = line.split('\t').map(str::trim);
    let state = parts.next().filter(|s| !s.is_empty())?;
    let title = parts.next().unwrap_or_default();
    let by = parts.next().unwrap_or_default();
    let mut v = json!({ "state": state, "title": title });
    if title.is_empty() {
        // Media Player with nothing open says "paused" too.
        if state != "playing" && parts.clone().next().unwrap_or_default().is_empty() {
            return None;
        }
        // A film often has no title inside: then the name of its file.
        let file = parts.next().and_then(|u| url::Url::parse(u).ok()).and_then(|u| u.to_file_path().ok());
        v["title"] = json!(file.as_deref().and_then(|f| f.file_stem()).map(|n| n.to_string_lossy()));
    }
    if !by.is_empty() {
        v["by"] = json!(by);
    }
    Some(v)
}

pub(crate) async fn battery() -> Option<Value> {
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).map(|s| s.trim().to_owned()).unwrap_or_default();
    battery_from(std::fs::read_dir("/sys/class/power_supply").ok()?.flatten().map(|d| {
        let d = d.path();
        (read(d.join("type")), read(d.join("scope")), read(d.join("capacity")), read(d.join("status")))
    }))
}

/// This computer's battery, not that of a mouse (scope "Device").
fn battery_from(supplies: impl Iterator<Item = (String, String, String, String)>) -> Option<Value> {
    supplies.into_iter().find_map(|(kind, scope, capacity, status)| {
        (kind == "Battery" && scope != "Device")
            .then(|| capacity.parse::<u8>().ok())
            .flatten()
            .map(|p| json!({ "percent": p, "charging": matches!(status.as_str(), "Charging" | "Full") }))
    })
}

/// The open windows, the one used last first (the search service follows
/// them; `lswt` cannot say which is in front).
pub async fn windows() -> Vec<Value> {
    let answer = ask_search(json!({ "op": "windows" })).await;
    answer.ok().and_then(|v| v["windows"].as_array().cloned()).unwrap_or_default()
}

/// Everything `iliada see` adds to the appearance and the volume. What this
/// computer does not have is left out.
pub async fn see(v: &mut Value) {
    let (windows, wifi, bluetooth, steps, media, battery) =
        tokio::join!(windows(), wifi(), bluetooth(), brightness_steps(), media_now(), battery());
    v["in_front"] = json!(windows.iter().find(|w| w["in_front"] == true).map(|w| w["app"].clone()));
    v["windows"] = windows
        .iter()
        .map(|w| {
            let mut out = json!({ "app": w["app"], "title": w["title"] });
            for state in ["minimized", "full_screen"] {
                if w[state] == true {
                    out[state] = json!(true);
                }
            }
            out
        })
        .collect();
    let mut add = |k: &str, x: Option<Value>| {
        if let Some(x) = x {
            v[k] = x;
        }
    };
    let questions = open_questions();
    add("waiting_for_the_persons_answer", (!questions.is_empty()).then(|| json!(questions)));
    add("wifi", wifi);
    add("bluetooth", bluetooth.map(|on| json!(if on { "on" } else { "off" })));
    add("brightness_percent", steps.map(|s| json!(percent_of(s))));
    add("media", media);
    add("battery", battery);
}

/// The permission question a program with these arguments shows
/// (`iliada-prompt --app GIMP --wants "use your camera" ...`): its app has not
/// started yet, and waits for the person.
fn question(args: &[&str]) -> Option<String> {
    let program = args.first()?.rsplit('/').next()?;
    if program.trim_matches('.').trim_end_matches("-wrapped") != "iliada-prompt" {
        return None;
    }
    let after = |name: &str| args.iter().position(|a| *a == name).and_then(|i| args.get(i + 1));
    let text: String = format!("{} wants to {}", after("--app")?, after("--wants")?)
        .chars()
        .map(|c| if c.is_control() || matches!(c, '<' | '>') { ' ' } else { c })
        .take(160)
        .collect();
    Some(text)
}

fn open_questions() -> Vec<String> {
    // Not a program inside an app's sandbox that only calls itself so.
    let here = std::fs::read_link("/proc/self/ns/user").ok();
    let programs = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    programs
        .filter(|p| p.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|p| {
            let line = std::fs::read(p.path().join("cmdline")).ok()?;
            let line = String::from_utf8_lossy(&line);
            let asks = question(&line.trim_end_matches('\0').split('\0').collect::<Vec<_>>())?;
            (std::fs::read_link(p.path().join("ns/user")).ok() == here).then_some(asks)
        })
        .collect()
}

/// The windows to change: every window of `app` when minimizing, else the
/// one used last; without `app`, the one in front that is not Homer's.
fn chosen<'a>(windows: &'a [Value], ids: &[String], all: bool) -> Vec<&'a Value> {
    let app = |w: &Value| w["app"].as_str().unwrap_or_default().to_owned();
    if ids.is_empty() {
        return windows
            .iter()
            .find(|w| w["minimized"] != true && !OWN.contains(&app(w).as_str()))
            .into_iter()
            .collect();
    }
    let its = windows.iter().filter(|w| ids.iter().any(|i| i.eq_ignore_ascii_case(&app(w))));
    its.take(if all { usize::MAX } else { 1 }).collect()
}

/// `None`: not one of these tools.
pub async fn run(name: &str, input: &Value) -> Option<Result<Value>> {
    Some(match name {
        "set_wifi" => set_wifi(input).await,
        "set_bluetooth" => set_bluetooth(input).await,
        "set_brightness" => set_brightness(input).await,
        "set_power_mode" => set_power_mode(input).await,
        "media" => media(input).await,
        "set_search_engine" => set_search_engine(input),
        "change_window" => change_window(input).await,
        "all_windows" => all_windows(input).await,
        "take_screenshot" => {
            let mut argv = vec!["iliada-screenshot".to_owned()];
            argv.extend((input["choose"] == true).then(|| "--choose".to_owned()));
            start(&argv).map(|()| json!({ "screenshot": "started" }))
        }
        "session" => session(input).await,
        _ => return None,
    })
}

fn wanted(input: &Value) -> Result<bool> {
    input["on"].as_bool().context("\"on\" must be true or false")
}

async fn set_wifi(input: &Value) -> Result<Value> {
    let on = wanted(input)?;
    ensure!(wifi().await.is_some(), either("this computer has no Wi-Fi", "αυτός ο υπολογιστής δεν έχει Wi-Fi"));
    output("nmcli", &["radio", "wifi", if on { "on" } else { "off" }]).await?;
    Ok(json!({ "wifi": if on { "on" } else { "off" } }))
}

async fn set_bluetooth(input: &Value) -> Result<Value> {
    let on = wanted(input)?;
    ensure!(has_bluetooth(), either("this computer has no Bluetooth", "αυτός ο υπολογιστής δεν έχει Μπλουτούθ"));
    if on {
        // Switched off by a key or another program: it must be let first.
        let _ = output("rfkill", &["unblock", "bluetooth"]).await;
    }
    output("bluetoothctl", &["power", if on { "on" } else { "off" }]).await?;
    Ok(json!({ "bluetooth": if on { "on" } else { "off" } }))
}

async fn set_brightness(input: &Value) -> Result<Value> {
    let steps = brightness_steps().await.context(either(
        "this screen's brightness can't be changed from the computer",
        "η φωτεινότητα αυτής της οθόνης δεν αλλάζει από τον υπολογιστή",
    ))?;
    let percent = match (input["percent"].as_i64(), input["change"].as_i64()) {
        (Some(p), _) => p,
        (None, Some(by)) => percent_of(steps) + by,
        _ => bail!("give a percent, or a change"),
    }
    .clamp(1, 100);
    let to = step_for(percent, steps.1).to_string();
    output("busctl", &["--user", "set-property", DAEMON[0], DAEMON[1], DAEMON[2], "DisplayBrightness", "i", &to])
        .await?;
    Ok(json!({ "brightness_percent": percent }))
}

async fn set_power_mode(input: &Value) -> Result<Value> {
    let mode = input["mode"].as_str().unwrap_or_default();
    ensure!(["power-saver", "balanced", "performance"].contains(&mode), "there is no power mode called {mode:?}");
    let there = output("powerprofilesctl", &["list"]).await?;
    ensure!(
        there.contains(&format!("{mode}:")),
        either("this computer has no such power mode", "αυτός ο υπολογιστής δεν έχει τέτοια λειτουργία ενέργειας")
    );
    output("powerprofilesctl", &["set", mode]).await?;
    Ok(json!({ "power_mode": mode }))
}

async fn media(input: &Value) -> Result<Value> {
    let what = input["do"].as_str().unwrap_or_default();
    ensure!(["play", "pause", "next", "previous"].contains(&what), "it can play, pause, next or previous");
    let players = output("playerctl", &["-a", "status", "--format", "{{lc(status)}}\t{{playerInstance}}"]).await;
    let players = players.unwrap_or_default();
    let player =
        heard(&players).split_once('\t').map(|(_, p)| p).context(either("nothing is playing", "δεν παίζει τίποτα"))?;
    match what {
        // Quiet means all of them.
        "pause" => output("playerctl", &["-a", "pause"]).await?,
        _ => output("playerctl", &["-p", player, what]).await?,
    };
    Ok(json!({ "media": what }))
}

fn set_search_engine(input: &Value) -> Result<Value> {
    let name = input["engine"].as_str().unwrap_or_default();
    let engine = SearchEngine::from_name(name).with_context(|| {
        let known = SearchEngine::ALL.map(SearchEngine::name).join(", ");
        format!("searches cannot use {name:?}, only {known}")
    })?;
    engine.choose()?;
    Ok(json!({ "searches_with": engine.name() }))
}

async fn change_window(input: &Value) -> Result<Value> {
    let change = input["do"].as_str().unwrap_or_default();
    let name = input["app"].as_str().unwrap_or_default().trim();
    let (title, ids) = if name.is_empty() { (String::new(), Vec::new()) } else { crate::tools::names_of(name).await };
    if !ids.is_empty() {
        crate::tools::wait_while_opening(&title, &ids).await;
    }
    let open = windows().await;
    let picked = chosen(&open, &ids, change == "minimize");
    match picked.first() {
        None if ids.is_empty() => bail!(either("no window is open", "δεν υπάρχει ανοιχτό παράθυρο")),
        None => bail!(say!("{title} is not open", "δεν είναι ανοιχτή η εφαρμογή {title}")),
        _ => {}
    }
    for w in &picked {
        ask_search(json!({ "op": "change_window", "identifier": w["identifier"], "change": change })).await?;
    }
    Ok(json!({ "window": if title.is_empty() { picked[0]["title"].clone() } else { json!(title) }, "now": change }))
}

/// The windows to minimize or close together. Homer's own stays when closing,
/// as his answer is in it.
fn together<'a>(windows: &'a [Value], what: &str) -> Vec<&'a Value> {
    let homers = |w: &Value| OWN.contains(&w["app"].as_str().unwrap_or_default());
    windows.iter().filter(|w| if what == "close" { !homers(w) } else { w["minimized"] != true }).collect()
}

async fn all_windows(input: &Value) -> Result<Value> {
    let what = input["do"].as_str().unwrap_or_default();
    ensure!(["minimize", "close"].contains(&what), "it can minimize or close them");
    let open = windows().await;
    let picked = together(&open, what);
    for w in &picked {
        let id = &w["identifier"];
        let asked = match what {
            "close" => json!({ "op": "close_window", "identifier": id }),
            _ => json!({ "op": "change_window", "identifier": id, "change": "minimize" }),
        };
        // One that has just gone by itself must not keep the rest open.
        if let Err(e) = ask_search(asked).await {
            ensure!(!windows().await.iter().any(|w| &w["identifier"] == id), e);
        }
    }
    Ok(json!({ "all_windows": what, "windows": picked.len() }))
}

async fn session(input: &Value) -> Result<Value> {
    let what = input["do"].as_str().unwrap_or_default();
    match what {
        "lock" => output("loginctl", &["lock-session"]).await.map(drop)?,
        "sleep" => output("systemctl", &["suspend"]).await.map(drop)?,
        // COSMIC asks the person, so nothing open is lost by mistake.
        "restart" => start(&["cosmic-osd".into(), "restart".into()])?,
        "shut_down" => start(&["cosmic-osd".into(), "shutdown".into()])?,
        "log_out" => start(&["cosmic-osd".into(), "log-out".into()])?,
        _ => bail!("it can lock, sleep, restart, shut_down or log_out"),
    }
    let asked = matches!(what, "restart" | "shut_down" | "log_out");
    Ok(json!({ "session": what, "waits_for_the_person": asked }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_permission_question_is_seen() {
        let asks = ["iliada-prompt", "--app", "Firefox", "--wants", "access your Downloads folder", "--purpose", "x"];
        assert_eq!(question(&asks).as_deref(), Some("Firefox wants to access your Downloads folder"));
        let wrapped = ["/nix/store/x/bin/.iliada-prompt-wrapped", "--app", "A<b>", "--wants", "play sound"];
        assert_eq!(question(&wrapped).as_deref(), Some("A b  wants to play sound"));
        // Something to read, not a question; and other programs.
        assert_eq!(question(&["iliada-prompt", "--app", "Firefox", "--notice", "Broken"]), None);
        assert_eq!(question(&["cat", "--app", "Firefox", "--wants", "play sound"]), None);
        assert_eq!(question(&[""]), None);
    }

    #[test]
    fn wifi_is_read_from_network_manager() {
        assert_eq!(
            wifi_from("ethernet:connected:Wired connection 1\nloopback:connected (externally):lo", "enabled"),
            None
        );
        assert_eq!(wifi_from("wifi:unavailable:\n", "disabled"), Some(json!("off")));
        assert_eq!(wifi_from("wifi:disconnected:\n", "enabled"), Some(json!("on, not connected")));
        assert_eq!(
            wifi_from("wifi:connected:Home\\: 5G\nwifi-p2p:disconnected:", "enabled"),
            Some(json!({ "connected_to": "Home: 5G" }))
        );
    }

    #[test]
    fn brightness_never_turns_the_screen_off() {
        assert_eq!(step_for(0, 255), 3);
        assert_eq!(step_for(1, 7), 1);
        assert_eq!((step_for(50, 400), step_for(100, 400), step_for(900, 400)), (200, 400, 400));
        for p in [1, 10, 35, 99, 100] {
            assert_eq!(percent_of((step_for(p, 19200), 19200)), p);
        }
    }

    #[test]
    fn the_battery_is_the_computers_own() {
        let s = |k: &str, scope: &str, c: &str, st: &str| (k.to_owned(), scope.to_owned(), c.to_owned(), st.to_owned());
        let found =
            [s("Mains", "", "", ""), s("Battery", "Device", "20", "Discharging"), s("Battery", "", "81", "Charging")];
        assert_eq!(battery_from(found.into_iter()), Some(json!({ "percent": 81, "charging": true })));
        assert_eq!(battery_from([s("Battery", "Device", "20", "")].into_iter()), None);
    }

    #[test]
    fn closing_everything_leaves_homer_open() {
        let w = |app: &str, id: &str, minimized: bool| json!({ "app": app, "identifier": id, "minimized": minimized });
        let open = [w("org.iliada.Assistant", "1", false), w("edit", "2", true), w("Files", "3", false)];
        let ids = |v: Vec<&Value>| v.iter().map(|w| w["identifier"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(ids(together(&open, "close")), ["2", "3"]);
        assert_eq!(ids(together(&open, "minimize")), ["1", "3"]);
        assert!(together(&[], "close").is_empty());
    }

    #[test]
    fn this_window_is_never_homers_own() {
        let w = |app: &str, id: &str, minimized: bool| json!({ "app": app, "identifier": id, "minimized": minimized });
        let open = [
            w("org.iliada.Assistant", "1", false),
            w("edit", "2", true),
            w("Files", "3", false),
            w("files", "4", false),
        ];
        let ids = |v: Vec<&Value>| v.iter().map(|w| w["identifier"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(ids(chosen(&open, &[], false)), ["3"]);
        assert_eq!(ids(chosen(&open, &["files".into()], false)), ["3"]);
        assert_eq!(ids(chosen(&open, &["files".into()], true)), ["3", "4"]);
        assert!(chosen(&open, &["firefox".into()], true).is_empty());
    }

    #[test]
    fn what_plays_has_a_name() {
        let song = media_from("playing\tWaterloo\tABBA\tfile:///m/02.mp3").unwrap();
        assert_eq!(song, json!({ "state": "playing", "title": "Waterloo", "by": "ABBA" }));
        let film = media_from("paused\t\t\tfile:///home/me/Videos/Heart%20of%20Stone.mkv").unwrap();
        assert_eq!(film, json!({ "state": "paused", "title": "Heart of Stone" }));
        assert_eq!(media_from(""), None);
        assert_eq!(media_from("paused\t\t\t"), None, "a player with nothing open");
        // A song paused earlier and a film that plays.
        assert_eq!(heard("paused\tone\nplaying\ttwo"), "playing\ttwo");
        assert_eq!((heard("paused\tone\npaused\ttwo"), heard("")), ("paused\tone", ""));
    }

    #[test]
    fn every_choice_reads_as_plain_words() {
        for t in tools() {
            let props = t.schema["properties"].as_object().unwrap();
            let choices = props.values().find_map(|p| p["enum"].as_array()).cloned().unwrap_or(vec![json!("")]);
            let mut said: Vec<String> = choices
                .iter()
                .map(|c| describe(t.name, &json!({ "do": c, "mode": c, "engine": c, "on": true })).expect(t.name))
                .collect();
            said.dedup();
            assert_eq!(said.len(), choices.len(), "{}: {said:?}", t.name);
        }
    }
}
