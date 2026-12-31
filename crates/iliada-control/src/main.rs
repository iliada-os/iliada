//! `iliada-control`: Homer's control of other apps (the user service), and
//! the person's switches for it.
//!
//! ```text
//! iliada-control serve            the service (a systemd user unit)
//! iliada-control stop             stop Homer now (the banner's Stop)
//! iliada-control stop-or-lock     Super+Escape: stop Homer while he uses an app, else lock the screen
//! iliada-control status           what Homer may use
//! iliada-control on | off         the global switch
//! iliada-control allow <app>      let Homer use an app (bundle id, host:<program> or screen)
//! iliada-control deny <app>
//! iliada-control forget <app>     ask again next time
//! iliada-control note <title> <text>   a new note in Text Editor (an intent)
//! iliada-control files <what> ...      find, list, read, move... files (intents; see files.rs)
//! iliada-control contacts <what> ...   find, add, import... people (intents; see contacts.rs)
//! iliada-control calendar <what> ...   what is on, add, import... (intents; see calendar.rs)
//! ```

use anyhow::{Context, Result};
use iliada_bundle::control::{Control, ControlPolicy};
use iliada_types::lang::either;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

async fn request(tool: &str) -> Result<serde_json::Value> {
    let path = iliada_control::socket_path().context("XDG_RUNTIME_DIR is not set")?;
    let stream = tokio::net::UnixStream::connect(&path).await.context("Homer's app control is not running")?;
    let (r, mut w) = stream.into_split();
    w.write_all(format!("{}\n", serde_json::json!({ "tool": tool })).as_bytes()).await?;
    let line = BufReader::new(r).lines().next_line().await?.unwrap_or_default();
    Ok(serde_json::from_str(&line)?)
}

/// Whether Super+Escape locks the screen, as the power menu says it does:
/// always, but for the moments when Homer is using an app.
fn locks(answer: Option<&serde_json::Value>) -> bool {
    answer.is_none_or(|a| a["busy"] != true)
}

/// The person's calendar, for the reminders.
fn calendar() -> Option<iliada_control::calendar::Calendar> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME")?);
    let data = std::env::var_os("XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), std::path::PathBuf::from);
    iliada_control::calendar::Calendar::new(&home, &data, &iliada_bundle::trash::home_trash()?).ok()
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // After "--" (intents.rs) a value may start with "-", as a list does.
    if let Some(i) = args.iter().position(|a| a == "--") {
        args.remove(i);
    }
    let cmd = args.first().map(String::as_str).unwrap_or("serve");
    let path = ControlPolicy::default_path().context("HOME is not set")?;
    match cmd {
        "serve" => {
            tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).init();
            let sock = iliada_control::socket_path().context("XDG_RUNTIME_DIR is not set")?;
            if let (Some(calendar), Some(home)) = (calendar(), std::env::var_os("HOME")) {
                let note = std::path::Path::new(&home).join(".local/state/iliada/reminded");
                std::thread::spawn(move || iliada_control::reminders::run(calendar, &note));
            }
            let server = iliada_control::server::Server::new(iliada_control::server::Config::user());
            iliada_control::server::serve(server, &sock).await?;
        }
        "stop" | "stop-or-lock" => {
            // Told to stop in any case: he may be between two steps.
            let r = request("stop").await;
            if cmd == "stop-or-lock" && locks(r.as_ref().ok()) {
                let done = std::process::Command::new("loginctl").arg("lock-session").status()?;
                anyhow::ensure!(done.success(), "the screen could not be locked");
                return Ok(());
            }
            // Shown even when the service was not running.
            let _ = std::process::Command::new("notify-send")
                .args([
                    "--app-name=Homer",
                    "--icon=org.iliada.Assistant",
                    either("Homer stopped", "Ο Όμηρος σταμάτησε"),
                    either(
                        "Homer won't touch your apps until you ask again.",
                        "Δεν θα αγγίξει τις εφαρμογές σας μέχρι να του το ξαναζητήσετε.",
                    ),
                ])
                .status();
            r?;
        }
        "status" => {
            let p = ControlPolicy::load(&path);
            println!("Homer may use other apps: {}", if p.enabled { "yes" } else { "no" });
            for (app, c) in &p.apps {
                println!("  {app}: {c:?}");
            }
            if let Ok(r) = request("status").await
                && r["stopped"] == true
            {
                println!("Stopped until the next message to Homer.");
            }
        }
        "on" | "off" => {
            let mut p = ControlPolicy::load(&path);
            p.enabled = cmd == "on";
            p.save(&path)?;
        }
        "note" => {
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from).context("HOME is not set")?;
            let title = args.get(1).map(String::as_str).unwrap_or("Note");
            let text = args.get(2).map(String::as_str).unwrap_or("");
            let note = iliada_control::note::write(&home, title, text)?;
            println!("{}", note.display());
            let _ = std::process::Command::new("cosmic-edit")
                .arg(&note)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
        "files" => {
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from).context("HOME is not set")?;
            let trash = iliada_bundle::trash::home_trash().context("HOME is not set")?;
            println!("{}", iliada_control::files::Files::new(&home, &trash)?.run(&args[1..])?);
        }
        "library" if args.get(1).is_some_and(|a| a == "play-next") => iliada_control::library::play_next(),
        "library" => {
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from).context("HOME is not set")?;
            let trash = iliada_bundle::trash::home_trash().context("HOME is not set")?;
            let config =
                std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), std::path::PathBuf::from);
            let library = iliada_control::library::Library {
                files: &iliada_control::files::Files::new(&home, &trash)?,
                config: config.join("cosmic"),
                open: iliada_control::library::open,
                play: iliada_control::library::play,
            };
            println!("{}", library.run(&args[1..])?);
        }
        "settings" => {
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from).context("HOME is not set")?;
            let config =
                std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), std::path::PathBuf::from);
            let desk = iliada_control::settings::Desk {
                config: config.join("cosmic"),
                system: "/run/current-system/sw/share/cosmic".into(),
                launchers: "/var/lib/iliada-desktop/applications".into(),
            };
            println!("{}", desk.run(&args[1..])?);
        }
        "contacts" | "calendar" => {
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from).context("HOME is not set")?;
            let data =
                std::env::var_os("XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), std::path::PathBuf::from);
            let trash = iliada_bundle::trash::home_trash().context("HOME is not set")?;
            let said = if cmd == "contacts" {
                iliada_control::contacts::Contacts::new(&home, &data, &trash)?.run(&args[1..])?
            } else {
                iliada_control::calendar::Calendar::new(&home, &data, &trash)?.run(&args[1..])?
            };
            println!("{said}");
        }
        "allow" | "deny" | "forget" => {
            let app = args.get(1).context("which app? (its id, host:<program>, or screen)")?;
            let mut p = ControlPolicy::load(&path);
            p.set(
                app,
                match cmd {
                    "allow" => Control::Allow,
                    "deny" => Control::Deny,
                    _ => Control::Ask,
                },
            );
            p.save(&path)?;
        }
        _ => {
            eprintln!(
                "usage: iliada-control [serve | stop | stop-or-lock | status | on | off | allow <app> | deny <app> | forget <app> | note <title> <text> | files <what> ... | library <what> ... | settings <what> ... | contacts <what> ... | calendar <what> ...]"
            );
            std::process::exit(2);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::locks;
    use serde_json::json;

    #[test]
    fn super_escape_locks_the_screen_unless_homer_is_busy() {
        assert!(!locks(Some(&json!({ "text": "stopped", "busy": true }))));
        assert!(locks(Some(&json!({ "text": "stopped", "busy": false }))));
        // An older service that does not say, or none at all.
        assert!(locks(Some(&json!({ "text": "stopped" }))));
        assert!(locks(None));
    }
}
