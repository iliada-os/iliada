//! `iliada`: one command for apps, tools, services, updates and backups.
//!
//!   iliada list | search <word> | install <name>… | remove <name>… | update
//!   iliada tool list | tool add <pkg>… | tool remove <pkg>…
//!   iliada service list | service enable <name> | service disable <name>
//!   iliada system update | system apply | system status
//!   iliada account status | sign-in | backup | restore | recovery-key | enter-key | sign-out
//!   iliada backup status | sign-in | enable <name> | now | list | restore <owner/iliada_name> | sign-out
//!   iliada ask "install firefox and turn on ssh"      (or just `iliada ask` for a conversation)
//!   iliada assistant status | on | off | mode ask|auto | model <id> | key
//!   iliada assistant email status | set <address> [--server …] | test <to> | remove
//!   iliada permissions [list | show <app> | set <app> <capability> <value> | reset [<app>] | check] [--json]
//!   iliada dnd on|off|toggle|status [--until HH:MM | --for 1h]   (Do Not Disturb)
//!   iliada report                                    (this computer's hardware, to share for help)
//!
//! Apps are `.app` bundles from agora (no rebuild, no root). Everything
//! else goes through the Iliada system service, which checks that you are an
//! administrator; no sudo. Everything here is also in the Settings app.

mod account;
mod act;
mod dnd;
mod homer;
mod permissions;
mod report;

use std::io::IsTerminal;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use iliada_notify::lang::either;
use iliada_notify::say;
use iliada_store::{Store, StoreConfig, translate};
use iliada_system::protocol::{Backup, Event, Request};
use iliada_system::{client, settings};

const EXAMPLES: &str = "\
Examples:
  iliada install firefox          an app (it goes into Applications)
  iliada install python git       software for the terminal
  iliada install ssh              turn on a service (here: log in from other computers)
  iliada search database          find something
  iliada remove python            remove it again
  iliada system update            update Iliada itself
  iliada ask \"turn on dark mode\"  ask Homer, the assistant
  iliada permissions show gimp    what an app may use, and its worst case

Everything here is also in agora and in Settings.";

#[derive(Parser)]
#[command(
    name = "iliada",
    version,
    about = "Apps, software, services, updates and backups",
    after_help = EXAMPLES,
    arg_required_else_help = true
)]
struct Cli {
    /// Show the full build output.
    #[arg(short, long, global = true)]
    verbose: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Everything in agora: apps, software and services.
    List,
    /// Find something in agora ("iliada search database").
    Search { word: String },
    /// Install apps, software (python, node, ffmpeg…) or turn on services (ssh, nginx…).
    Install {
        #[arg(required = true)]
        names: Vec<String>,
        /// Build apps that aren't in agora from Debian's package without asking.
        #[arg(long)]
        build: bool,
        /// When one can't be installed, go on with the others (and say which failed at the end).
        #[arg(long)]
        keep_going: bool,
        /// Show a notification when done (the Setup Assistant installs apps this way, in the background).
        #[arg(long, hide = true)]
        notify: bool,
        /// Afterwards, make this app the web browser (links, web pages) and put it in the dock.
        #[arg(long, hide = true, value_name = "APP")]
        default_browser: Option<String>,
    },
    /// Remove apps or software, or turn services off.
    Remove {
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// Update apps (and install any on your app list that are missing).
    Update,
    /// Any command-line program from nixpkgs, by its package name.
    Tool {
        #[command(subcommand)]
        cmd: ToolCmd,
    },
    /// Services: list them; enable/disable starting them at boot.
    Service {
        #[command(subcommand)]
        cmd: ServiceCmd,
    },
    /// What changed on this computer, and when (every change is recorded).
    History {
        /// How many changes to show.
        #[arg(short = 'n', long, default_value_t = 20)]
        count: usize,
    },
    /// Iliada itself.
    System {
        #[command(subcommand)]
        cmd: SystemCmd,
    },
    /// Your Iliada account: sign in, and back up your desktop settings (encrypted here first).
    Account {
        #[command(subcommand)]
        cmd: account::AccountCmd,
    },
    /// Back up apps and settings to a private GitHub repository.
    Backup {
        #[command(subcommand)]
        cmd: BackupCmd,
    },
    /// The computer's language: en (English) or el (Ελληνικά). No name: show it.
    Language { name: Option<String> },
    /// Ask Homer, the assistant, to do something (no text: a conversation).
    Ask {
        /// Homer mode: Homer working in this folder (Ctrl+O at a shell prompt).
        #[arg(long)]
        here: bool,
        /// With --here: a fresh conversation, not this folder's last one.
        #[arg(long)]
        new: bool,
        text: Vec<String>,
    },
    /// Do one thing now, as Homer would ("iliada do open Files", "iliada do set_volume percent=40"); alone: everything there is.
    Do {
        /// The action, e.g. open, search_in_browser, set_volume; or plain words, e.g. light mode.
        action: Option<String>,
        /// Its details, as name=value (or the rest of the words).
        details: Vec<String>,
    },
    /// What is on the screen now: open windows, volume, appearance (JSON).
    See,
    /// Homer's settings (the assistant).
    Assistant {
        #[command(subcommand)]
        cmd: AssistantCmd,
    },
    /// What every app may use: list, show, set, reset, check, limit (`--json` for agents).
    Permissions(permissions::Args),
    /// Do Not Disturb: no banners and no sounds; notifications still go to the Notification Center.
    Dnd(dnd::Args),
    /// Save a report on this computer's hardware (graphics, screens, Wi-Fi,
    /// sound, sleep, errors) as a text file, to share when something doesn't work.
    Report {
        /// Where to save it (default: the Desktop, or your home folder).
        #[arg(short, long)]
        output: Option<std::path::PathBuf>,
    },
    /// Tell the people who make Iliada what is wrong or missing. Only what you
    /// write and the version are sent, to a private list.
    Feedback {
        /// What to say.
        #[arg(required_unless_present = "show_errors")]
        text: Vec<String>,
        /// Add the recent errors, without names, files or addresses.
        #[arg(long)]
        errors: bool,
        /// Show the errors that --errors would add, and send nothing.
        #[arg(long, conflicts_with_all = ["errors", "contact"])]
        show_errors: bool,
        /// An email address, if you would like an answer.
        #[arg(long)]
        contact: Option<String>,
    },
}

#[derive(Subcommand)]
enum AssistantCmd {
    Status,
    On,
    Off,
    /// ask: every action needs your OK; auto: it acts on its own.
    Mode {
        mode: String,
    },
    /// The model it uses: a Claude id, or an OpenRouter one ("deepseek/deepseek-v4-flash").
    Model {
        model: String,
    },
    /// on: it may also run commands as you; off: only Iliada's own actions.
    FullAccess {
        on: String,
    },
    /// Set your API key (read from the terminal, not the command line).
    Key,
    /// Your email account, which Homer sends email from.
    Email {
        #[command(subcommand)]
        cmd: EmailCmd,
    },
}

#[derive(Subcommand)]
enum EmailCmd {
    Status,
    /// Set the account (the password is read from the terminal). Common
    /// providers (Gmail, Outlook, iCloud, …) need only the address.
    Set {
        address: String,
        /// The name shown with your address.
        #[arg(long)]
        name: Option<String>,
        /// Outgoing (SMTP) server.
        #[arg(long)]
        server: Option<String>,
        #[arg(long)]
        port: Option<u16>,
        /// tls (port 465), starttls (587), or none (a server on this computer only).
        #[arg(long)]
        security: Option<String>,
        /// Sign-in name, if it isn't the address.
        #[arg(long)]
        username: Option<String>,
    },
    /// Send a test email.
    Test {
        to: String,
    },
    Remove,
}

#[derive(Subcommand)]
enum ToolCmd {
    List,
    Add { packages: Vec<String> },
    Remove { packages: Vec<String> },
}

#[derive(Subcommand)]
enum ServiceCmd {
    List,
    Enable { name: String },
    Disable { name: String },
}

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum OnOff {
    On,
    Off,
}

#[derive(Subcommand)]
enum SystemCmd {
    /// Version, updates, backup.
    Status,
    /// Install the newest Iliada release.
    Update,
    /// Take test updates (the newest work, between releases): on or off.
    Testing { state: OnOff },
    /// Tell the person in their session when an update is ready (once per
    /// version; run by a user timer).
    #[command(hide = true)]
    Notify,
    /// Apply /etc/iliada (after editing settings.toml or configuration.nix).
    Apply,
}

#[derive(Subcommand)]
enum BackupCmd {
    Status,
    /// Sign in to GitHub (you approve a code in your browser).
    SignIn,
    /// Back up to the private repository iliada_<name>.
    Enable {
        name: String,
    },
    /// Back up now.
    Now,
    /// Your backups on GitHub.
    List,
    /// Restore apps and settings from a backup.
    Restore {
        repo: String,
    },
    /// Stop backing up and forget the sign-in.
    SignOut,
}

/// Run a request on the system service, showing its progress.
async fn system(request: Request, verbose: bool) -> Result<serde_json::Value> {
    let interactive = std::io::stderr().is_terminal();
    let what = request.activity();
    if !what.is_empty() {
        eprintln!("{what}…");
    }
    let mut on_event = |e: &Event| match e {
        Event::Log { line } if verbose => eprintln!("{line}"),
        Event::Log { line } if interactive => {
            let short: String = line.chars().take(100).collect();
            eprint!("\r\x1b[2K  {short}");
        }
        Event::SignInCode { code, url } => {
            eprintln!("\nOpen {url} and enter the code:  {code}\n");
            eprintln!("Waiting for you to approve it on GitHub…");
        }
        _ => {}
    };
    let r = client::call(&request, &mut on_event).await;
    if interactive && !verbose {
        eprint!("\r\x1b[2K");
    }
    r
}

/// `en`, `english`, `el`, `greek`, `ελληνικά` or a locale, as one of the
/// locales Iliada comes in.
fn language_locale(name: &str) -> Option<&'static str> {
    let n = name.trim().to_lowercase();
    let short = match n.as_str() {
        "en" | "english" | "αγγλικά" => "en",
        "el" | "gr" | "greek" | "ελληνικά" | "ελληνικα" => "el",
        other => other.split(['_', '.', '-']).next().unwrap_or(""),
    };
    settings::LANGUAGES.iter().map(|(l, _)| *l).find(|l| l.starts_with(&format!("{short}_")))
}

fn changed(v: &serde_json::Value) -> bool {
    v.get("changed").and_then(|c| c.as_bool()).unwrap_or(true)
}

fn ago(t: u64) -> String {
    iliada_system::ago(t)
}

async fn store() -> Result<Store> {
    Store::new(StoreConfig::from_env()?)
}

/// `iliada see | head -1`: the reader has what it wanted and is gone. That is
/// no crash, so nothing is said about one.
fn stop_quietly_when_nobody_reads() {
    let others = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if info.payload().downcast_ref::<String>().is_some_and(|m| nobody_reads(m)) {
            std::process::exit(0);
        }
        others(info);
    }));
}

fn nobody_reads(message: &str) -> bool {
    message.starts_with("failed printing to stdout") && message.contains("os error 32")
}

#[tokio::main]
async fn main() -> Result<()> {
    stop_quietly_when_nobody_reads();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()))
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    let v = cli.verbose;
    match cli.cmd {
        Cmd::List => {
            let s = store().await?;
            let (catalog, installed) = (s.catalog().await?, s.installed());
            println!("Apps (iliada install <name>)");
            for a in &catalog.apps {
                let mark = match installed.get(&a.id) {
                    Some(i) if i.version == a.version => "installed",
                    Some(_) => "update available",
                    None => "",
                };
                println!("  {:<20} {:<10} {:<34} {mark}", a.name, a.category, a.summary);
            }
            let st = client::status().await.ok();
            use iliada_system::software::{CATALOG, Kind};
            for (kind, title) in [
                (Kind::Software, "Software for the terminal (iliada install <id>)"),
                (Kind::Service, "Services (iliada install <id> turns one on)"),
            ] {
                println!("\n{title}");
                for i in CATALOG.iter().filter(|i| i.kind == kind) {
                    let on = st.as_ref().is_some_and(|st| match kind {
                        Kind::Software => st.tools.iter().any(|t| t == i.id),
                        Kind::Service => st.services.iter().any(|x| x.name == i.id && x.on),
                    });
                    let mark = match (kind, on) {
                        (_, false) => "",
                        (Kind::Software, true) => "installed",
                        (Kind::Service, true) => "on",
                    };
                    println!("  {:<12} {:<16} {:<44} {mark}", i.id, i.name, i.summary);
                }
            }
        }
        Cmd::Search { word } => search(&word).await?,
        Cmd::Report { output } => {
            eprintln!("Looking at this computer…");
            let path = report::write(output).await?;
            println!("{}", path.display());
            eprintln!("Saved. It is plain text: read it before you share it.");
        }
        Cmd::Feedback { show_errors: true, .. } => println!("{}", iliada_system::feedback::recent_errors().await),
        Cmd::Feedback { text, errors, contact, .. } => {
            let errors = if errors { Some(iliada_system::feedback::recent_errors().await) } else { None };
            iliada_system::feedback::send(&text.join(" "), contact.as_deref(), errors.as_deref()).await?;
            println!("Sent. Thank you.");
        }
        Cmd::Install { names, build, keep_going: false, notify: false, default_browser: None } => {
            install(names, build, v).await?;
        }
        Cmd::Install { names, build, notify, default_browser, .. } => {
            let r = install_each(names, build, notify, v).await;
            // The browser chosen in the Setup Assistant opens links, and sits in the dock.
            if let Some(browser) = default_browser
                && let Err(e) = make_default_browser(&browser)
            {
                eprintln!("{browser} could not be made the default browser: {e:#}");
            }
            r?
        }
        Cmd::Remove { names } => remove(names, v).await?,
        Cmd::Update => {
            let r = store().await?.sync().await?;
            for a in r.installed.iter().chain(&r.updated) {
                eprintln!("✓ {a}");
            }
            for (a, e) in &r.failed {
                eprintln!("✗ {a}: {e}");
            }
            if r.installed.is_empty() && r.updated.is_empty() && r.failed.is_empty() {
                eprintln!("All apps are up to date.");
            }
        }
        Cmd::Tool { cmd: ToolCmd::List } => {
            for t in client::status().await?.tools {
                println!("{t}");
            }
        }
        Cmd::Tool { cmd: ToolCmd::Add { packages } } => {
            let r = system(Request::AddTools { packages }, v).await?;
            eprintln!("{}", if changed(&r) { "Installed." } else { "Already installed." });
        }
        Cmd::Tool { cmd: ToolCmd::Remove { packages } } => {
            let r = system(Request::RemoveTools { packages }, v).await?;
            eprintln!("{}", if changed(&r) { "Removed." } else { "None of those are installed." });
        }
        Cmd::Service { cmd: ServiceCmd::List } => {
            // Installed and started at boot are settings (kept after a
            // restart); "now" is what is running (`systemctl start/stop`).
            println!("{:<12} {:<10} {:<9} {:<9} ", "SERVICE", "INSTALLED", "AT BOOT", "NOW");
            for s in client::status().await?.services {
                let now = iliada_system::settings::unit_of_service(&s.name)
                    .filter(|_| s.on)
                    .map(|u| {
                        let active = std::process::Command::new("systemctl")
                            .args(["is-active", "--quiet", u])
                            .stdin(std::process::Stdio::null())
                            .status()
                            .is_ok_and(|st| st.success());
                        if active { "running" } else { "stopped" }
                    })
                    .unwrap_or("");
                let (installed, boot) = match (s.on, s.boot) {
                    (false, _) => ("no", ""),
                    (true, true) => ("yes", "yes"),
                    (true, false) => ("yes", "no"),
                };
                println!("{:<12} {:<10} {:<9} {:<9} {}", s.name, installed, boot, now, s.description);
            }
        }
        Cmd::Language { name: None } => {
            let s = client::status().await?;
            let name = settings::LANGUAGES.iter().find(|(l, _)| *l == s.language).map_or("English", |(_, n)| n);
            println!("{name} ({})", s.language);
        }
        Cmd::Language { name: Some(name) } => {
            let Some(locale) = language_locale(&name) else {
                bail!("Iliada comes in English (en) and Greek (el), not {name:?}");
            };
            let r = system(Request::SetLanguage { locale: locale.to_owned() }, v).await?;
            if changed(&r) {
                eprintln!("Done. Log out and back in to see Iliada in the new language.");
            } else {
                eprintln!("This computer is already in that language.");
            }
        }
        Cmd::History { count } => {
            for c in iliada_system::changes(count)? {
                println!("{:<16} {}", ago(c.time), c.what);
            }
        }
        Cmd::Service { cmd } => {
            let (name, boot) = match cmd {
                ServiceCmd::Enable { name } => (name, true),
                ServiceCmd::Disable { name } => (name, false),
                ServiceCmd::List => unreachable!(),
            };
            let r = system(Request::SetServiceBoot { name: name.clone(), boot }, v).await?;
            let what = if boot { "starts at every boot" } else { "doesn't start at boot (systemctl start starts it)" };
            eprintln!("{name} {}{what}.", if changed(&r) { "now " } else { "already " });
        }
        Cmd::System { cmd: SystemCmd::Status } => {
            let s = client::status().await?;
            println!("Iliada {} on {}", iliada_system::update::describe(&s.version), s.hostname);
            if s.system_update.testing {
                println!("Takes test updates (iliada system testing off: only releases)");
            }
            match (&s.system_update.latest, s.system_update.last_check) {
                (Some(l), _) if iliada_system::update::newer(l, &s.version) => {
                    println!("Iliada {l} is available: iliada system update")
                }
                (_, Some(t)) => println!("Up to date (checked {})", ago(t)),
                _ => println!("Not checked for updates yet"),
            }
            if let Some(b) = &s.busy {
                println!("Busy: {b}");
            }
        }
        Cmd::System { cmd: SystemCmd::Update } => {
            let r = system(Request::UpdateSystem, v).await?;
            if r["updated"].as_bool() == Some(true) {
                eprintln!("Iliada {} is installed. Restart to finish.", r["version"].as_str().unwrap_or("?"));
            } else {
                eprintln!("Iliada is up to date.");
            }
        }
        Cmd::System { cmd: SystemCmd::Notify } => update_notice().await?,
        Cmd::System { cmd: SystemCmd::Testing { state } } => {
            let on = state == OnOff::On;
            let r = system(Request::SetTestingUpdates { on }, v).await?;
            eprintln!(
                "{}",
                match (changed(&r), on) {
                    (true, true) =>
                        "This computer now takes test updates: the newest work, before it is released. They come often and may have problems; each one can be undone from the boot menu.",
                    (true, false) =>
                        "This computer now takes only releases. It stays on the test update it has until the next release.",
                    (false, true) => "This computer already takes test updates.",
                    (false, false) => "This computer already takes only releases.",
                }
            );
            if r["newer"].as_bool() == Some(true) {
                eprintln!("An update is available: iliada system update");
            }
        }
        Cmd::System { cmd: SystemCmd::Apply } => {
            system(Request::Apply, v).await?;
            eprintln!("Done.");
        }
        Cmd::Account { cmd } => account::run(cmd).await?,
        Cmd::Backup { cmd } => backup(cmd, v).await?,
        Cmd::Ask { here: true, new, text } => homer::run(text.join(" "), new).await?,
        Cmd::Ask { text, .. } => ask(text.join(" ")).await?,
        Cmd::Do { action: None, .. } => act::list(),
        Cmd::Do { action: Some(action), details } => {
            println!("{}", act::run(&store().await?, &action, &details).await?)
        }
        Cmd::See => println!("{:#}", iliada_assistant::tools::see().await),
        Cmd::Assistant { cmd } => assistant(cmd, v).await?,
        Cmd::Permissions(args) => permissions::run(args).await?,
        Cmd::Dnd(args) => dnd::run(args)?,
    }
    Ok(())
}

/// The name people type for an app: "LibreOffice Writer" is `libreoffice-writer`.
fn short_name(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

fn is_app(id: &str, name: &str, typed: &str) -> bool {
    let t = typed.to_lowercase();
    id == typed || name.to_lowercase() == t || short_name(name) == t
}

fn not_in_store(name: &str) -> anyhow::Error {
    anyhow::anyhow!(
        "there is nothing called \"{name}\" in agora. Look for it with `iliada search {name}`. \
         Any other command-line program from nixpkgs can be installed with `iliada tool add {name}`."
    )
}

fn names(items: &[&iliada_system::software::Item]) -> String {
    items.iter().map(|i| i.name).collect::<Vec<_>>().join(", ")
}

/// Install apps and software, turn on services: whatever each name is.
async fn install(names_typed: Vec<String>, build: bool, v: bool) -> Result<()> {
    use iliada_system::software::{Kind, lookup};
    let (mut software, mut services, mut apps) = (Vec::new(), Vec::new(), Vec::new());
    // Built here from the maker's own download (Google Chrome).
    let mut makers = Vec::new();
    for n in &names_typed {
        if let Some(m) = translate::from_maker(n) {
            makers.push(m);
            continue;
        }
        match lookup(n) {
            Some(i) if i.kind == Kind::Software => software.push(i),
            Some(i) => services.push(i),
            None => apps.push(n.as_str()),
        }
    }
    // Every name is checked before anything is installed.
    let mut entries = Vec::new();
    // Not in agora, but Debian has it: Iliada can build it.
    let mut to_build = Vec::new();
    let debian = if apps.is_empty() { Vec::new() } else { translate::debian_apps() };
    let s = if apps.is_empty() { None } else { Some(store().await?) };
    if let Some(s) = &s {
        let catalog = s.catalog().await?;
        for n in apps {
            match catalog.apps.iter().find(|a| is_app(&a.id, &a.name, n)) {
                Some(e) => entries.push(e.clone()),
                None => to_build.push(translate::find(&debian, n).cloned().ok_or_else(|| not_in_store(n))?),
            }
        }
    }
    if !software.is_empty() {
        let packages = software.iter().map(|i| i.id.to_owned()).collect();
        let r = system(Request::AddTools { packages }, v).await?;
        if changed(&r) {
            eprintln!("{} installed. Open a new terminal to use it.", names(&software));
        } else {
            eprintln!("{} already installed.", names(&software));
        }
    }
    for i in services {
        let r = system(Request::SetService { name: i.id.into(), on: true }, v).await?;
        eprintln!(
            "{} {}.",
            i.name,
            if changed(&r) { "is installed and running; it starts at every boot" } else { "was already installed" }
        );
    }
    if let Some(s) = &s {
        for entry in &entries {
            if entry.network {
                eprintln!("{} uses the internet.", entry.name);
            }
            // A line per percent only where someone watches (a terminal), not in logs.
            let tty = std::io::stderr().is_terminal();
            if !tty {
                eprintln!("Downloading {}…", entry.name);
            }
            let last = std::sync::atomic::AtomicU64::new(u64::MAX);
            s.install(entry, &|d, t| {
                let pct = d * 100 / t.max(1);
                if tty && last.swap(pct, std::sync::atomic::Ordering::Relaxed) != pct {
                    eprint!("\rDownloading {}… {pct:>3}%", entry.name);
                }
            })
            .await?;
            eprintln!("{}{} is in Applications.", if tty { "\n" } else { "" }, entry.name);
        }
    }
    for app in &to_build {
        build_from_debian(app, build).await?;
    }
    for m in makers {
        build_from_maker(m).await?;
    }
    Ok(())
}

/// Install each name on its own, going on when one fails; with `notify`, a
/// desktop notification shows which app is downloading, then says how it
/// went (the Setup Assistant's apps).
async fn install_each(names_typed: Vec<String>, build: bool, notify: bool, v: bool) -> Result<()> {
    let greek = notify && iliada_notify::lang::in_greek();
    let total = names_typed.len();
    let (mut done, mut failed) = (Vec::new(), Vec::new());
    // The notification each step replaces, so there is only ever one; it
    // stays on screen until the next.
    let mut shown = None;
    for (i, n) in names_typed.into_iter().enumerate() {
        if notify {
            let (title, body) = progress_notice(&n, i + 1, total, greek);
            shown = notify_send(&title, &body, "--icon=folder-download-symbolic", shown, true).await.or(shown);
        }
        match install(vec![n.clone()], build, v).await {
            Ok(()) => done.push(n),
            Err(e) => {
                eprintln!("{n}: {e:#}");
                failed.push(n);
            }
        }
    }
    if notify {
        let (title, body) = install_notice(&done, &failed, greek);
        let icon = if failed.is_empty() { "--icon=emblem-ok-symbolic" } else { "--icon=dialog-warning-symbolic" };
        // A new notification, not a replacement: one that replaces the
        // progress keeps it on screen for good, where this one should go
        // after a few seconds like any other.
        if let Some(id) = shown {
            close_notification(id).await;
        }
        notify_send(&title, &body, icon, None, false).await;
    }
    anyhow::ensure!(failed.is_empty(), "{} could not be installed", and_list(&failed, false));
    Ok(())
}

/// A desktop notification from Iliada, in place of `replace` if given;
/// its id, to replace it later.
/// `stay`: keep it on screen until it is replaced (a popup otherwise goes
/// after a few seconds, long before a big download ends).
async fn notify_send(title: &str, body: &str, icon: &str, replace: Option<u32>, stay: bool) -> Option<u32> {
    let mut cmd = tokio::process::Command::new(system_tool("notify-send"));
    cmd.args(["--app-name=Iliada", "--print-id", icon]);
    if let Some(id) = replace {
        cmd.arg(format!("--replace-id={id}"));
    }
    if stay {
        cmd.arg("--expire-time=0");
    }
    let out = cmd.args([title, body]).stdin(std::process::Stdio::null()).output().await.ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// Take down a notification this program showed.
async fn close_notification(id: u32) {
    let _ = tokio::process::Command::new(system_tool("busctl"))
        .args(["--user", "call", "org.freedesktop.Notifications", "/org/freedesktop/Notifications"])
        .args(["org.freedesktop.Notifications", "CloseNotification", "u", &id.to_string()])
        .stdin(std::process::Stdio::null())
        .output()
        .await;
}

/// A program of the system's, by its full path when there is one (a user
/// service's PATH may not include it).
fn system_tool(name: &str) -> std::path::PathBuf {
    let full = std::path::Path::new("/run/current-system/sw/bin").join(name);
    if full.exists() { full } else { name.into() }
}

/// Make the app `name` (in Applications) the browser for links and web
/// pages, and put it in the dock after Files.
fn make_default_browser(name: &str) -> Result<()> {
    // iliada-appd writes each app's launcher here, naming its bundle.
    let bundle_line = format!("X-Iliada-Bundle=/Applications/{name}.app");
    let launcher = std::fs::read_dir("/var/lib/iliada-desktop/applications")?
        .flatten()
        .map(|e| e.path())
        .find(|p| std::fs::read_to_string(p).is_ok_and(|t| t.lines().any(|l| l == bundle_line)))
        .with_context(|| format!("{name} has no launcher (is it in Applications?)"))?;
    let file = launcher.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    for mime in ["x-scheme-handler/http", "x-scheme-handler/https", "text/html", "application/xhtml+xml"] {
        let ok = std::process::Command::new("xdg-mime").args(["default", &file, mime]).status()?.success();
        anyhow::ensure!(ok, "xdg-mime could not set {mime}");
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")))
        .context("no home folder")?;
    let favorites = base.join("cosmic/com.system76.CosmicAppList/v1/favorites");
    let original = std::fs::read_to_string(&favorites).or_else(|_| {
        std::fs::read_to_string("/run/current-system/sw/share/cosmic/com.system76.CosmicAppList/v1/favorites")
    })?;
    let migrated = migrate_dock(&original).unwrap_or_else(|| original.clone());
    let updated = with_in_dock(&migrated, file.trim_end_matches(".desktop")).unwrap_or(migrated);
    if updated != original {
        if let Some(dir) = favorites.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&favorites, updated)?;
    }
    Ok(())
}

/// Dock launcher ids that changed with an Iliada update. Docks from before
/// still name the old id; point them at the new app, or drop the old id if
/// the new one is already there. `None` when nothing to change.
///
/// Settings became COSMIC Settings in 0.2.6; the Store became agora later.
fn migrate_dock(favorites: &str) -> Option<String> {
    let mut current = favorites.to_owned();
    let mut changed = false;
    for (old, new) in [("org.iliada.Settings", "com.system76.CosmicSettings"), ("org.iliada.Store", "org.iliada.Agora")]
    {
        if let Some(next) = replace_dock_id(&current, old, new) {
            current = next;
            changed = true;
        }
    }
    changed.then_some(current)
}

fn replace_dock_id(favorites: &str, old: &str, new: &str) -> Option<String> {
    let old_q = format!("\"{old}\"");
    let new_q = format!("\"{new}\"");
    if !favorites.contains(&old_q) {
        return None;
    }
    if favorites.contains(&new_q) {
        let mut out = Vec::new();
        for line in favorites.lines() {
            if line.contains(&old_q) {
                continue;
            }
            out.push(line.to_owned());
        }
        Some(out.join("\n") + "\n")
    } else {
        Some(favorites.replace(&old_q, &new_q))
    }
}

/// The dock's favorites list (COSMIC's RON list of launcher ids) with `id`
/// added after Files; `None` when it is there already.
fn with_in_dock(favorites: &str, id: &str) -> Option<String> {
    let quoted = format!("\"{id}\"");
    if favorites.contains(&quoted) {
        return None;
    }
    let mut out = Vec::new();
    let mut added = false;
    for line in favorites.lines() {
        out.push(line.to_owned());
        if !added && line.contains("\"com.system76.CosmicFiles\"") {
            let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
            out.push(format!("{indent}{quoted},"));
            added = true;
        }
    }
    if !added {
        // No Files in the dock: first.
        let at = out.iter().position(|l| l.trim_start().starts_with('[')).map_or(0, |i| i + 1);
        out.insert(at, format!("    {quoted},"));
    }
    Some(out.join("\n") + "\n")
}

/// "Firefox", "Firefox and VLC", "Firefox, VLC and GIMP".
fn and_list(items: &[String], greek: bool) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} {} {last}", rest.join(", "), if greek { "και" } else { "and" }),
    }
}

/// "Downloading VLC (2 of 3)", while the Setup Assistant's apps come in.
fn progress_notice(name: &str, n: usize, total: usize, greek: bool) -> (String, String) {
    let count = match (total, greek) {
        (1, _) => String::new(),
        (_, false) => format!(" ({n} of {total})"),
        (_, true) => format!(" ({n} από {total})"),
    };
    if greek {
        (
            "Λήψη των εφαρμογών σας".into(),
            format!("Λήψη: {name}{count}. Κάθε εφαρμογή εμφανίζεται στις Εφαρμογές μόλις είναι έτοιμη."),
        )
    } else {
        (
            "Getting your apps".into(),
            format!("Downloading {name}{count}. Each app appears in Applications when it is ready."),
        )
    }
}

fn install_notice(done: &[String], failed: &[String], greek: bool) -> (String, String) {
    let (d, f) = (and_list(done, greek), and_list(failed, greek));
    if greek {
        return match (done.is_empty(), failed.is_empty()) {
            (_, true) => ("Οι εφαρμογές σας είναι έτοιμες".into(), format!("Στις Εφαρμογές: {d}.")),
            (true, false) => (
                "Οι εφαρμογές σας δεν εγκαταστάθηκαν".into(),
                format!("Ελέγξτε τη σύνδεση στο διαδίκτυο και πάρτε {f} από την Αγορά ή ζητήστε το από τον Όμηρο."),
            ),
            (false, false) => (
                "Κάποιες εφαρμογές δεν εγκαταστάθηκαν".into(),
                format!("Στις Εφαρμογές: {d}. Πάρτε αργότερα {f} από την Αγορά ή ζητήστε το από τον Όμηρο."),
            ),
        };
    }
    let are = if done.len() == 1 { "is" } else { "are" };
    match (done.is_empty(), failed.is_empty()) {
        (_, true) => ("Your apps are ready".into(), format!("{d} {are} in Applications.")),
        (true, false) => (
            "Your apps could not be installed".into(),
            format!("Check the internet connection, then get {f} from agora or ask Homer."),
        ),
        (false, false) => (
            "Some apps could not be installed".into(),
            format!("{d} {are} in Applications. Get {f} later from agora, or ask Homer."),
        ),
    }
}

/// An app whose licence keeps it out of agora: this computer downloads
/// it from its maker and makes it into a sandboxed app (and keeps it updated).
async fn build_from_maker(m: &translate::FromMaker) -> Result<()> {
    let store = StoreConfig::from_env()?;
    let list = store.app_list.unwrap_or_else(|| "/etc/iliada/apps.toml".into());
    let name = m.name;
    let from = translate::BuiltFrom::Url(m.url);
    let limit = std::time::Duration::from_secs(30 * 60);
    let r = translate::install(&store.apps_dir, &list, from, limit, &move |state| match state {
        translate::BuildState::Queued => eprintln!("Waiting to download {name}…"),
        translate::BuildState::Building => eprintln!("Downloading {name} from its maker and setting it up…"),
        _ => {}
    })
    .await;
    match r {
        Ok(()) => {
            eprintln!("{name} is in Applications.");
            Ok(())
        }
        Err(e) => anyhow::bail!("{name} could not be installed: {e:#}"),
    }
}

/// An app that isn't in agora: built from Debian's package on this
/// computer, after asking (or with --build).
async fn build_from_debian(app: &translate::DebianApp, yes: bool) -> Result<()> {
    eprintln!(
        "{} isn't in agora. Iliada can build it from Debian's package \"{}\": it becomes \
         an ordinary sandboxed app, but a few apps don't work this way.",
        app.name, app.package
    );
    if !yes {
        anyhow::ensure!(std::io::stdin().is_terminal(), "run `iliada install --build {}` to build it", app.package);
        eprint!("Build it? [y/N] ");
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        if !matches!(line.trim(), "y" | "Y" | "yes" | "Yes") {
            eprintln!("Not built.");
            return Ok(());
        }
    }
    let store = StoreConfig::from_env()?;
    let list = store.app_list.unwrap_or_else(|| "/etc/iliada/apps.toml".into());
    let name = app.name.clone();
    let from = translate::BuiltFrom::Debian(&app.package);
    let limit = std::time::Duration::from_secs(30 * 60);
    let r = translate::install(&store.apps_dir, &list, from, limit, &move |state| match state {
        translate::BuildState::Queued => eprintln!("Waiting to build {name}…"),
        translate::BuildState::Building => eprintln!("Building {name} (this takes a minute or two)…"),
        _ => {}
    })
    .await;
    match r {
        Ok(()) => {
            eprintln!("{} is in Applications.", app.name);
            Ok(())
        }
        Err(e) => anyhow::bail!("{} could not be built: {e:#}", app.name),
    }
}

/// Remove apps and software, turn services off.
async fn remove(names_typed: Vec<String>, v: bool) -> Result<()> {
    use iliada_system::software::{Kind, lookup};
    let s = store().await?;
    let installed = s.installed();
    let tools = client::status().await.map(|st| st.tools).unwrap_or_default();
    let (mut packages, mut shown, mut services, mut apps) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for n in &names_typed {
        if let Some(app) = installed.values().find(|i| is_app(&i.id, &i.name, n)) {
            apps.push(app.clone());
            continue;
        }
        match lookup(n) {
            Some(i) if i.kind == Kind::Software => {
                packages.push(i.id.to_owned());
                shown.push(i.name.to_owned());
            }
            Some(i) => services.push(i),
            None if tools.contains(n) => {
                packages.push(n.clone());
                shown.push(n.clone());
            }
            None => anyhow::bail!("\"{n}\" is not installed (`iliada list` shows what is)"),
        }
    }
    if !packages.is_empty() {
        let r = system(Request::RemoveTools { packages }, v).await?;
        let what = shown.join(", ");
        eprintln!("{}", if changed(&r) { format!("Removed {what}.") } else { format!("{what}: not installed.") });
    }
    for i in services {
        let r = system(Request::SetService { name: i.id.into(), on: false }, v).await?;
        eprintln!("{} {}.", i.name, if changed(&r) { "is removed" } else { "wasn't installed" });
    }
    for app in apps {
        eprintln!("Moved {} to the Trash.", s.trash(&app.id)?);
    }
    Ok(())
}

/// The apps that come from their makers and that `word` means, as `search`
/// prints them.
fn maker_lines(word: &str) -> Vec<String> {
    let word = word.trim().to_lowercase();
    translate::makers()
        .filter(|m| translate::is_looked_for(m, &word))
        .map(|m| {
            let size = format!("{} MB to download", m.download);
            format!("  {:<22} {:<36} iliada install {}", m.name, size, m.names[0])
        })
        .collect()
}

/// Apps, software and services that mention `word`.
async fn search(word: &str) -> Result<()> {
    use iliada_system::software::Kind;
    let w = word.to_lowercase();
    let mut found = false;
    // Apps agora has aren't offered again from Debian.
    let mut in_agora = Vec::new();
    match async { store().await?.catalog().await }.await {
        Ok(catalog) => {
            in_agora = catalog.apps.clone();
            let apps: Vec<_> = catalog
                .apps
                .iter()
                .filter(|a| [&a.id, &a.name, &a.summary, &a.category].iter().any(|f| f.to_lowercase().contains(&w)))
                .collect();
            if !apps.is_empty() {
                found = true;
                println!("Apps");
                for a in apps {
                    println!("  {:<22} {:<36} iliada install {}", a.name, a.summary, short_name(&a.name));
                }
            }
        }
        Err(e) => eprintln!("(agora's app list could not be reached: {e:#})"),
    }
    let makers = maker_lines(word);
    if !makers.is_empty() {
        found = true;
        println!("Apps from their makers");
        makers.iter().for_each(|l| println!("{l}"));
    }
    let items = iliada_system::software::search(word);
    for (kind, title) in [(Kind::Software, "Software for the terminal"), (Kind::Service, "Services")] {
        let list: Vec<_> = items.iter().filter(|i| i.kind == kind).collect();
        if !list.is_empty() {
            found = true;
            println!("{title}");
            for i in list {
                println!("  {:<22} {:<36} iliada install {}", i.name, i.summary, i.id);
            }
        }
    }
    // Not in agora, but Debian has it (Iliada builds it on this computer).
    let debian = translate::debian_apps();
    let more: Vec<_> =
        translate::search(&debian, word).into_iter().filter(|a| !translate::in_agora(&in_agora, a)).take(12).collect();
    if !more.is_empty() {
        found = true;
        println!("Not in agora yet: Iliada can build these from Debian's package");
        for a in more {
            let summary: String = a.summary.chars().take(36).collect();
            println!(
                "  {:<22} {:<36} iliada install {}",
                a.name.chars().take(22).collect::<String>(),
                summary,
                a.package
            );
        }
    }
    if !found {
        println!("Nothing in agora matches \"{word}\".");
        println!("Command-line programs from nixpkgs (search.nixos.org/packages): iliada tool add <name>");
    }
    Ok(())
}

struct Terminal;

#[async_trait::async_trait]
impl iliada_assistant::Frontend for Terminal {
    async fn approve(&self, action: &str) -> bool {
        eprint!("  Homer wants to: {action}. Allow? [y/N] ");
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        matches!(line.trim(), "y" | "Y" | "yes" | "Yes")
    }
    fn progress(&self, text: &str) {
        eprintln!("  {text}");
    }
}

async fn ask(text: String) -> Result<()> {
    let settings = client::status().await?.assistant;
    let mut a = iliada_assistant::Assistant::new(&settings)?;
    if !text.trim().is_empty() {
        println!("{}", a.send(&text, &Terminal).await?);
        return Ok(());
    }
    let mode = match a.mode() {
        iliada_system::protocol::AssistantMode::Ask => "it asks before doing anything",
        iliada_system::protocol::AssistantMode::Auto => "it acts on its own",
    };
    eprintln!("Homer, the Iliada assistant ({}; {mode}). An empty line ends.", settings.model);
    loop {
        eprint!("> ");
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line)? == 0 || line.trim().is_empty() {
            return Ok(());
        }
        match a.send(line.trim(), &Terminal).await {
            Ok(answer) => println!("{answer}\n"),
            Err(e) => eprintln!("{e:#}\n"),
        }
    }
}

async fn assistant(cmd: AssistantCmd, v: bool) -> Result<()> {
    use iliada_system::protocol::{AssistantMode, Provider};
    if let AssistantCmd::Email { cmd } = cmd {
        return email(cmd).await;
    }
    let mut s = client::status().await?.assistant;
    match cmd {
        AssistantCmd::Status => {
            let provider = Provider::of(&s.model);
            let key = if iliada_assistant::api::load_key(provider).is_some() { "set" } else { "not set" };
            let mode = match s.effective_mode() {
                AssistantMode::Auto => "auto (acts on its own)",
                AssistantMode::Ask => "ask (every action needs your OK)",
            };
            println!("Homer:       {}", if s.enabled { "on" } else { "off" });
            println!("Mode:        {mode}");
            println!("Full access: {}", if s.full_access { "on (may run commands as you)" } else { "off" });
            println!("Model:       {} ({})", s.model, provider.name());
            println!("API key:     {key}");
            println!("Spent:       ${:.4}", iliada_assistant::total_spent());
            return Ok(());
        }
        AssistantCmd::Key => {
            // Typed or pasted at the keyboard, or read from a file
            // (`iliada assistant key < key.txt`, a .env file works too).
            let mut text = String::new();
            if std::io::stdin().is_terminal() {
                eprint!("API key (Anthropic sk-ant-… or OpenRouter sk-or-…): ");
                std::io::stdin().read_line(&mut text)?;
            } else {
                std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)?;
            }
            let key = iliada_assistant::api::find_key(&text).unwrap_or(text.trim());
            let p = iliada_assistant::api::save_key(key)?;
            eprintln!("{} key saved (only you can read it).", p.name());
            return Ok(());
        }
        AssistantCmd::Email { .. } => unreachable!("handled above"),
        AssistantCmd::On => s.enabled = true,
        AssistantCmd::Off => s.enabled = false,
        AssistantCmd::Mode { mode } => {
            s.mode = match mode.as_str() {
                "ask" => AssistantMode::Ask,
                "auto" => AssistantMode::Auto,
                _ => anyhow::bail!("mode is \"ask\" or \"auto\""),
            };
            if s.mode == AssistantMode::Auto && !s.recommended_for_auto() {
                eprintln!("Note: {} may make more mistakes acting on its own than Opus, Fable or Sonnet.", s.model);
            }
        }
        AssistantCmd::Model { model } => s.model = model,
        AssistantCmd::FullAccess { on } => {
            s.full_access = match on.as_str() {
                "on" => true,
                "off" => false,
                _ => anyhow::bail!("full-access is \"on\" or \"off\""),
            }
        }
    }
    system(Request::SetAssistant { settings: s }, v).await?;
    eprintln!("Saved.");
    Ok(())
}

async fn email(cmd: EmailCmd) -> Result<()> {
    use iliada_assistant::email::{self, Email, EmailAccount, Security};
    match cmd {
        EmailCmd::Status => match email::load() {
            None => println!("No email account (iliada assistant email set you@example.com)."),
            Some(a) => {
                println!("Address:  {}", a.address);
                println!("Server:   {}:{} ({:?})", a.server, a.port(), a.security);
                println!("Password: {}", if email::has_password() { "saved" } else { "not set" });
            }
        },
        EmailCmd::Set { address, name, server, port, security, username } => {
            let mut a = EmailAccount::suggested(&address)
                .unwrap_or_else(|| EmailAccount { address: address.clone(), ..Default::default() });
            if let Some(s) = server {
                a.server = s;
            }
            anyhow::ensure!(!a.server.is_empty(), "give the outgoing mail server with --server");
            if let Some(s) = security {
                a.security = match s.as_str() {
                    "tls" => Security::Tls,
                    "starttls" => Security::Starttls,
                    "none" => Security::None,
                    _ => anyhow::bail!("security is tls, starttls or none"),
                };
            }
            a.port = port.or(a.port);
            a.name = name.unwrap_or_default();
            a.username = username.unwrap_or_default();
            a.validate()?;
            let password = if a.security == Security::None {
                None
            } else {
                eprint!("Password for {} (for Gmail, iCloud and others: an app password): ", a.username());
                let mut p = String::new();
                std::io::stdin().read_line(&mut p)?;
                Some(p.trim_end_matches(['\n', '\r']).to_owned())
            };
            email::save(&a, password.as_deref())?;
            eprintln!("Saved (only you can read it).");
        }
        EmailCmd::Test { to } => {
            let e = Email {
                to: vec![to.clone()],
                subject: "Iliada test email".into(),
                body: "This is a test email sent by Iliada.".into(),
                ..Default::default()
            };
            email::send(&e).await?;
            eprintln!("Sent to {to}.");
        }
        EmailCmd::Remove => {
            email::remove()?;
            eprintln!("Removed.");
        }
    }
    Ok(())
}

async fn backup(cmd: BackupCmd, v: bool) -> Result<()> {
    match cmd {
        BackupCmd::Status => {
            let b = client::status().await?.backup;
            if !b.available {
                println!("Backups to GitHub are not set up on this system.");
                return Ok(());
            }
            match (&b.account, &b.repo) {
                (None, _) => println!("Not signed in. Sign in with: iliada backup sign-in"),
                (Some(a), None) => println!("Signed in as {a}; not backing up yet: iliada backup enable <name>"),
                (Some(_), Some(r)) => {
                    let when = b.last_backup.map(ago).unwrap_or_else(|| "not yet".into());
                    println!("Backing up to github.com/{r} (last backup: {when})");
                }
            }
            if let Some(e) = &b.last_error {
                println!("Last backup failed: {e}");
            }
        }
        BackupCmd::SignIn => {
            let r = system(Request::BackupSignIn, v).await?;
            eprintln!("Signed in as {}.", r["account"].as_str().unwrap_or("?"));
        }
        BackupCmd::Enable { name } => {
            let r = system(Request::BackupEnable { name }, v).await?;
            eprintln!("Backing up to github.com/{}.", r["repo"].as_str().unwrap_or("?"));
        }
        BackupCmd::Now => {
            system(Request::BackupNow, v).await?;
            eprintln!("Backed up.");
        }
        BackupCmd::List => {
            let list: Vec<Backup> = client::call_as(&Request::BackupList, &mut |_| {}).await?;
            for b in list {
                println!("{:<40} {}", b.repo, b.updated);
            }
        }
        BackupCmd::Restore { repo } => {
            system(Request::Restore { repo }, v).await?;
            eprintln!("Restored. Your apps are being installed in the background.");
        }
        BackupCmd::SignOut => {
            system(Request::BackupSignOut, v).await?;
            eprintln!("Signed out; backups are off.");
        }
    }
    Ok(())
}

/// Whether "`latest` is available" is still true on this version.
fn notice_stands(latest: &str, installed: &str) -> bool {
    iliada_system::update::newer(latest, installed)
}

fn notice_title(version: &str) -> String {
    let version = iliada_system::update::describe(version);
    say!("Iliada {version} is available", "Η Ιλιάδα {version} είναι διαθέσιμη")
}

/// The kept notices about updates that are no longer waiting (`waiting` is
/// the one that is): installed since, or passed over for a newer one.
fn old_notices(kept: &[iliada_notify::Notification], waiting: Option<&str>) -> Vec<u32> {
    let waiting = waiting.map(notice_title);
    // In either language: the computer's may have changed since.
    let of_an_update = |s: &str| {
        (s.starts_with("Iliada ") && s.ends_with(" is available"))
            || (s.starts_with("Η Ιλιάδα ") && s.ends_with(" είναι διαθέσιμη"))
    };
    kept.iter()
        .filter(|n| n.app_name == "Iliada" && of_an_update(&n.summary))
        .filter(|n| waiting.as_ref() != Some(&n.summary))
        .map(|n| n.id)
        .collect()
}

/// Take them out of the Notification Center. Not being able to is no reason
/// to keep the news of an update from anyone.
fn remove_old_notices(waiting: Option<&str>) {
    use iliada_notify::proto::{Request, Response, call};
    if let Ok(Response::Notifications { items }) = call(&Request::List) {
        for id in old_notices(&items, waiting) {
            let _ = call(&Request::Dismiss { id });
        }
    }
}

/// "Iliada 0.2.3 is available", once per version, with an Update button
/// that opens Settings (its first page is Updates).
async fn update_notice() -> Result<()> {
    let s = client::status().await?;
    let latest = s.system_update.latest.clone().filter(|latest| notice_stands(latest, &s.version));
    remove_old_notices(latest.as_deref());
    let Some(latest) = latest else { return Ok(()) };
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".local/state")))
        .context("no home folder")?
        .join("iliada/update-notice");
    if std::fs::read_to_string(&state).is_ok_and(|v| v.trim() == latest) {
        return Ok(());
    }
    if let Some(dir) = state.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&state, &latest)?;
    let mut notice = tokio::process::Command::new("notify-send")
        .args([
            "--app-name=Iliada",
            "--icon=software-update-available",
            either("--action=update=Update", "--action=update=Ενημέρωση"),
            // Clicking the notice itself (where buttons aren't shown).
            either("--action=default=Open Settings", "--action=default=Άνοιγμα Ρυθμίσεων"),
            // It stays until dismissed: easy to miss otherwise.
            "--expire-time=0",
            "--wait",
            &notice_title(&latest),
            either(
                "Update in a few clicks. Your apps and files stay as they are, and you can go back to this version.",
                "Ενημερώστε με λίγα κλικ. Οι εφαρμογές και τα αρχεία σας μένουν όπως είναι, και μπορείτε να επιστρέψετε σε αυτή την έκδοση.",
            ),
        ])
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("showing the notification")?;
    use tokio::io::{AsyncBufReadExt, BufReader};
    let mut lines = BufReader::new(notice.stdout.take().context("notify-send says nothing")?).lines();
    let mut look = tokio::time::interval(std::time::Duration::from_secs(5));
    let pressed = loop {
        tokio::select! {
            line = lines.next_line() => break line?.unwrap_or_default(),
            _ = look.tick() => {
                // Updated meanwhile, in Settings: nothing is waiting any more.
                if let Ok(s) = client::status().await && !notice_stands(&latest, &s.version) {
                    remove_old_notices(None);
                    return Ok(());
                }
            }
        }
    };
    if matches!(pressed.trim(), "update" | "default") {
        // User services have a short PATH; the system's programs are here.
        let settings = "/run/current-system/sw/bin/iliada-settings";
        let settings = if std::path::Path::new(settings).exists() { settings } else { "iliada-settings" };
        std::process::Command::new(settings).spawn().context("opening Iliada Settings")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn search_finds_the_apps_that_come_from_their_makers() {
        for word in ["cursor", "Cursor", "codex", "vs code", "chrome"] {
            let lines = maker_lines(word);
            assert_eq!(lines.len(), 1, "{word}: {lines:?}");
            // What it says to type is a name `install` knows, without quotes.
            let typed = lines[0].split("iliada install ").nth(1).unwrap();
            assert!(!typed.contains(' ') && translate::from_maker(typed).is_some(), "{typed}");
        }
        assert!(maker_lines("inkscape").is_empty() && maker_lines(" ").is_empty());
    }

    #[test]
    fn the_update_notice_goes_once_it_is_installed() {
        assert!(notice_stands("0.2.19", "0.2.18"));
        assert!(!notice_stands("0.2.19", "0.2.19"));
        assert!(!notice_stands("0.2.19", "0.2.20"));
    }

    #[test]
    fn notices_of_installed_updates_are_cleared_away() {
        let notice = |id, app: &str, summary: &str| iliada_notify::Notification {
            id,
            app_id: app.into(),
            app_name: app.into(),
            icon: String::new(),
            summary: summary.into(),
            body: String::new(),
            actions: Vec::new(),
            urgency: Default::default(),
            time: 0,
        };
        let kept = [
            notice(1, "Iliada", "Iliada 0.2.18 is available"),
            notice(2, "Iliada", "Iliada 0.2.19 is available"),
            notice(3, "Iliada", "Your apps are ready"),
            notice(4, "Shop", "Iliada mug is available"),
            notice(5, "Iliada", &iliada_notify::lang::with(true, || notice_title("0.2.17"))),
        ];
        iliada_notify::lang::with(false, || {
            assert_eq!(old_notices(&kept, None), [1, 2, 5]);
            assert_eq!(old_notices(&kept, Some("0.2.19")), [1, 5]);
        });
        iliada_notify::lang::with(true, || assert_eq!(notice_title("0.2.17"), "Η Ιλιάδα 0.2.17 είναι διαθέσιμη"));
    }

    #[test]
    fn language_names() {
        assert_eq!(language_locale("el"), Some("el_GR.UTF-8"));
        assert_eq!(language_locale("Ελληνικά"), Some("el_GR.UTF-8"));
        assert_eq!(language_locale("greek"), Some("el_GR.UTF-8"));
        assert_eq!(language_locale("en_US.UTF-8"), Some("en_US.UTF-8"));
        assert_eq!(language_locale("fr"), None);
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn old_docks_point_settings_at_cosmic_settings() {
        let old = "[\n    \"com.system76.CosmicFiles\",\n    \"org.iliada.Settings\",\n    \"org.iliada.Agora\",\n]\n";
        assert_eq!(
            migrate_dock(old).unwrap(),
            "[\n    \"com.system76.CosmicFiles\",\n    \"com.system76.CosmicSettings\",\n    \"org.iliada.Agora\",\n]\n"
        );
        let both = "[\n    \"org.iliada.Settings\",\n    \"com.system76.CosmicSettings\",\n]\n";
        assert_eq!(migrate_dock(both).unwrap(), "[\n    \"com.system76.CosmicSettings\",\n]\n");
        let last = "[\n    \"org.iliada.Agora\",\n    \"org.iliada.Settings\"\n]\n";
        assert_eq!(
            migrate_dock(last).unwrap(),
            "[\n    \"org.iliada.Agora\",\n    \"com.system76.CosmicSettings\"\n]\n"
        );
        assert_eq!(migrate_dock("[\n    \"com.system76.CosmicSettings\",\n]\n"), None);
    }

    #[test]
    fn old_docks_point_store_at_agora() {
        let old = "[\n    \"com.system76.CosmicFiles\",\n    \"org.iliada.Store\",\n    \"org.iliada.Assistant\",\n]\n";
        assert_eq!(
            migrate_dock(old).unwrap(),
            "[\n    \"com.system76.CosmicFiles\",\n    \"org.iliada.Agora\",\n    \"org.iliada.Assistant\",\n]\n"
        );
        let both = "[\n    \"org.iliada.Store\",\n    \"org.iliada.Agora\",\n]\n";
        assert_eq!(migrate_dock(both).unwrap(), "[\n    \"org.iliada.Agora\",\n]\n");
        let from_before_settings = "[\n    \"org.iliada.Settings\",\n    \"org.iliada.Store\",\n]\n";
        assert_eq!(
            migrate_dock(from_before_settings).unwrap(),
            "[\n    \"com.system76.CosmicSettings\",\n    \"org.iliada.Agora\",\n]\n"
        );
        assert_eq!(migrate_dock("[\n    \"org.iliada.Agora\",\n]\n"), None);
    }

    #[test]
    fn the_browser_goes_into_the_dock_after_files() {
        let dock = "[\n    \"com.system76.CosmicFiles\",\n    \"org.iliada.Agora\",\n]\n";
        let chrome = "iliada-org.debian.google-chrome-stable";
        let with = with_in_dock(dock, chrome).unwrap();
        assert_eq!(
            with,
            "[\n    \"com.system76.CosmicFiles\",\n    \"iliada-org.debian.google-chrome-stable\",\n    \"org.iliada.Agora\",\n]\n"
        );
        assert_eq!(with_in_dock(&with, chrome), None, "already there");
        let no_files = with_in_dock("[\n    \"org.iliada.Agora\",\n]\n", chrome).unwrap();
        assert!(no_files.starts_with("[\n    \"iliada-org.debian.google-chrome-stable\","));
    }

    #[test]
    fn lists_read_like_a_sentence() {
        assert_eq!(and_list(&s(&["Firefox"]), false), "Firefox");
        assert_eq!(and_list(&s(&["Firefox", "VLC"]), false), "Firefox and VLC");
        assert_eq!(and_list(&s(&["Firefox", "VLC", "GIMP"]), false), "Firefox, VLC and GIMP");
        assert_eq!(and_list(&s(&["Firefox", "VLC"]), true), "Firefox και VLC");
    }

    #[test]
    fn the_notice_says_what_happened() {
        let (t, b) = install_notice(&s(&["Firefox", "VLC"]), &[], false);
        assert_eq!((t.as_str(), b.as_str()), ("Your apps are ready", "Firefox and VLC are in Applications."));
        let (t, b) = install_notice(&s(&["Firefox"]), &s(&["Google Chrome"]), false);
        assert_eq!(t, "Some apps could not be installed");
        assert_eq!(b, "Firefox is in Applications. Get Google Chrome later from agora, or ask Homer.");
        let (t, _) = install_notice(&[], &s(&["VLC"]), false);
        assert_eq!(t, "Your apps could not be installed");
        let (t, b) = install_notice(&s(&["VLC"]), &[], true);
        assert_eq!((t.as_str(), b.as_str()), ("Οι εφαρμογές σας είναι έτοιμες", "Στις Εφαρμογές: VLC."));
    }

    #[test]
    fn the_download_notice_counts_the_apps() {
        let (_, b) = progress_notice("VLC", 2, 3, false);
        assert_eq!(b, "Downloading VLC (2 of 3). Each app appears in Applications when it is ready.");
        let (_, b) = progress_notice("VLC", 1, 1, false);
        assert!(b.starts_with("Downloading VLC. "));
        let (_, b) = progress_notice("VLC", 2, 3, true);
        assert!(b.starts_with("Λήψη: VLC (2 από 3)."));
    }
}
