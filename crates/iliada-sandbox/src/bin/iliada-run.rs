//! `iliada-run`: start an app from /Applications inside its sandbox.
//!
//!     iliada-run /Applications/Calculator.app
//!     iliada-run org.debian.jq -- --version
//!
//! This is what desktop entries exported by `iliada-appd` execute, so apps
//! are never started outside a sandbox.
//!
//!     iliada-run --search-extension /Applications/GitHub.app
//!
//! starts a Search extension for the search service: always in the
//! namespace sandbox, its stdin and stdout the service's pipe to it, and
//! nothing else (ADR 0009).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use iliada_bundle::policy::{self, AppFacts, Key, Policy, Value};
use iliada_bundle::{Bundle, IsolationTier};
use iliada_sandbox::appdir::Folder;
use iliada_sandbox::cloud_hypervisor::CloudHypervisorBackend;
use iliada_sandbox::together::{self, Together};
use iliada_sandbox::tools;
use iliada_sandbox::{Grants, HostIsolationConfig, NetworkPolicy, SandboxSpec, Shared, SoundSockets, backend_for};
use iliada_types::{Capability, KnownDir};

const APPLICATIONS: &str = "/Applications";

fn usage() -> ! {
    eprintln!("usage: iliada-run [--config <isolation.json>] [--search-extension] <bundle.app | app-id> [args...]");
    std::process::exit(2);
}

fn find_bundle(target: &str) -> Result<Bundle> {
    if Path::new(target).exists() {
        return Ok(Bundle::open(target)?);
    }
    for e in std::fs::read_dir(APPLICATIONS).with_context(|| format!("reading {APPLICATIONS}"))?.flatten() {
        if let Ok(b) = Bundle::open(e.path())
            && b.info.id.as_str() == target
        {
            return Ok(b);
        }
    }
    bail!("no bundle {target:?} (not a path, and no app with that id in {APPLICATIONS})")
}

/// Per-user private storage, like macOS `~/Library/Containers/<id>`.
fn data_dir(app: &str) -> Result<PathBuf> {
    let base = match std::env::var_os("XDG_DATA_HOME") {
        Some(x) => PathBuf::from(x),
        None => PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?).join(".local/share"),
    };
    Ok(base.join("iliada/apps").join(app))
}

fn chromium_app(id: &str) -> bool {
    let id = id.to_lowercase();
    id.contains("google-chrome") || id.contains("chromium")
}

fn wayland_socket() -> Option<PathBuf> {
    let display = std::env::var_os("WAYLAND_DISPLAY")?;
    let path = PathBuf::from(display);
    let path = if path.is_absolute() { path } else { PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(path) };
    path.exists().then_some(path)
}

/// A display socket for this app that marks it as sandboxed. Without one
/// (a compositor without security contexts) the app gets the desktop's
/// socket, as before, and a warning says so.
fn secure_display(host: &Path, app: &str) -> Option<iliada_sandbox::wayland::SecureDisplay> {
    let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("iliada/wayland");
    match iliada_sandbox::wayland::secure_display(host, &dir, app) {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("iliada-run: {app} gets the desktop's own display: {e:#}");
            None
        }
    }
}

/// The user asked for this app to run in its own micro-VM (Settings →
/// Privacy → Extra isolation): `~/.config/iliada/extra-isolation` lists app ids.
fn extra_isolation(app: &str) -> bool {
    let Some(home) = home() else { return false };
    let cfg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    std::fs::read_to_string(cfg.join("iliada/extra-isolation"))
        .map(|t| t.lines().any(|l| l.trim() == app))
        .unwrap_or(false)
}

fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(home()?.join(".config")))
}

fn sound_sockets() -> Option<SoundSockets> {
    let run = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let (pw, pulse) = (run.join("pipewire-0"), run.join("pulse/native"));
    let s = SoundSockets { pipewire: pw.exists().then_some(pw), pulse: pulse.exists().then_some(pulse) };
    (s.pipewire.is_some() || s.pulse.is_some()).then_some(s)
}

/// What the prompt says the app wants to do.
fn wants(key: Key) -> String {
    match key {
        Key::Folder(d) => format!("access your {} folder", d.name()),
        Key::Network => "use the internet".into(),
        Key::Sound => "play sound".into(),
        // The same words as the capability, which the prompt translates.
        Key::Developer => Capability::Developer.to_string(),
        other => iliada_types::lang::with(false, || format!("use your {}", other.label().to_lowercase())),
    }
}

/// Ask the user, in a window Iliada draws (never the app). `None`: no
/// answer (closed, or no display): denied this time, asked again next time.
fn ask(bundle: &Bundle, key: Key, purpose: &str) -> Option<bool> {
    // Automated tests (no one to click): ILIADA_ASSUME=allow|deny answers
    // questions not decided yet, and is not remembered.
    match std::env::var("ILIADA_ASSUME").as_deref() {
        Ok("allow") => return Some(true),
        Ok("deny") => return Some(false),
        _ => {}
    }
    let mut cmd = std::process::Command::new("iliada-prompt");
    cmd.args(["--app", &bundle.info.name, "--wants", &wants(key), "--purpose", purpose]);
    if let Some(icon) = iliada_bundle::desktop_icon(&bundle, Path::new(iliada_bundle::DESKTOP_EXPORT)) {
        cmd.arg("--icon").arg(icon);
    }
    let mut window = cmd.spawn().ok()?;
    let Some(answer) = answer_while(&mut window, || bundle.layout.root().exists()) else {
        // Removed while it asked: nothing is left to open.
        std::process::exit(0);
    };
    match answer.ok()?.code() {
        Some(0) => Some(true),
        Some(1) => Some(false),
        _ => None,
    }
}

/// Waits for the question's answer. `None`: the app went to the Trash
/// meanwhile, and its question was closed. An update puts the new app in the
/// old one's place, so it has to be missing for a moment to count as gone.
fn answer_while(
    window: &mut std::process::Child,
    there: impl Fn() -> bool,
) -> Option<std::io::Result<std::process::ExitStatus>> {
    let mut missing = 0;
    loop {
        match window.try_wait() {
            Ok(None) => {}
            Ok(Some(status)) => return Some(Ok(status)),
            Err(e) => return Some(Err(e)),
        }
        missing = if there() { 0 } else { missing + 1 };
        if missing > 5 {
            let _ = window.kill();
            let _ = window.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// How `bundle` is isolated: its own setting, or the person's Extra
/// isolation for it, or High security mode for every app.
fn tier_for(bundle: &Bundle, host: &HostIsolationConfig) -> IsolationTier {
    if host.high_security || extra_isolation(bundle.info.id.as_str()) {
        IsolationTier::MicroVm
    } else {
        bundle.info.isolation
    }
}

/// An app that fails sooner than this, without a window, never opened.
const AT_ONCE: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether an app that ended never really opened. Not if it was told to end
/// (128 and the signal).
fn failed_at_once(code: Option<i32>, after: std::time::Duration) -> bool {
    after < AT_ONCE && code.is_some_and(|c| ![0, 128 + 2, 128 + 9, 128 + 15].contains(&c))
}

/// From the dock or agora there is no terminal: without a window, a click
/// on the app does nothing at all.
fn say_it_closed(bundle: &Bundle) {
    use std::io::IsTerminal;
    // A command-line tool that fails tells the program that started it.
    if !bundle.has_windows() || wayland_socket().is_none() || std::io::stderr().is_terminal() {
        return;
    }
    let mut cmd = std::process::Command::new("iliada-prompt");
    cmd.args(["--app", &bundle.info.name, "--notice", iliada_bundle::CLOSED_AT_ONCE]);
    if let Some(icon) = iliada_bundle::desktop_icon(&bundle, Path::new(iliada_bundle::DESKTOP_EXPORT)) {
        cmd.arg("--icon").arg(icon);
    }
    let _ = cmd.spawn();
}

/// Tell the person, in a window, that their permissions file has a mistake.
fn notice(bundle: &Bundle, problems: &[policy::Problem]) {
    let first = problems.first().map(ToString::to_string).unwrap_or_default();
    eprintln!("iliada-run: {first}");
    if wayland_socket().is_none() {
        return;
    }
    let text = iliada_types::say!(
        "Your permissions file has a mistake, so {} opens without your folders, camera, microphone, sound or internet until it is fixed. {first} Settings > Privacy can reset it.",
        "Το αρχείο αδειών σας έχει λάθος, οπότε η εφαρμογή {} ανοίγει χωρίς φακέλους, κάμερα, μικρόφωνο, ήχο ή διαδίκτυο μέχρι να διορθωθεί. {first} Μπορείτε να το επαναφέρετε από τις Ρυθμίσεις > Απόρρητο.",
        bundle.info.name
    );
    let mut cmd = std::process::Command::new("iliada-prompt");
    cmd.args(["--app", &bundle.info.name, "--notice", &text]);
    let _ = cmd.spawn();
}

/// What this app may use (`~/.config/iliada/permissions.toml` and the
/// computer's limits in `/etc/iliada/permissions.toml`), asking now about
/// anything not decided yet, and the network it gets.
fn grants(bundle: &Bundle, tier: IsolationTier) -> (Grants, NetworkPolicy) {
    let facts = AppFacts::from_bundle(bundle, tier);
    // Two starts at once asked the same thing twice: the second waits, and
    // finds the answer saved.
    let _asking = runtime_dir().and_then(|run| together::one_question_at_a_time(&run, bundle.info.id.as_str()).ok());
    let mut policy = Policy::load();
    if !policy.readable() {
        notice(bundle, &policy.problems());
    }
    let mut answers = Vec::new();
    for key in policy.report(&facts).asks {
        let purpose = facts.declared.get(&key).cloned().unwrap_or_default();
        if let Some(allow) = ask(bundle, key, &purpose) {
            let yes = if key.folder().is_some() { Value::ReadWrite } else { Value::Allow };
            answers.push((key, if allow { yes } else { Value::Deny }));
        }
    }
    if std::env::var_os("ILIADA_ASSUME").is_some() {
        // Not remembered.
        for (k, v) in &answers {
            let _ = policy.set(&facts, *k, *v);
        }
    } else if policy.readable() && (policy.user.problems.is_empty() || !answers.is_empty()) {
        // Remember the answers, and keep the file's summaries current.
        let apps = policy::installed_programs();
        let result = policy.edit(&apps, |p| {
            for (k, v) in &answers {
                p.set(&facts, *k, *v)?;
            }
            Ok(())
        });
        if let Err(e) = result {
            eprintln!("iliada-run: could not save the permissions file: {e}");
            for (k, v) in &answers {
                let _ = policy.set(&facts, *k, *v);
            }
        }
    }

    let report = policy.report(&facts);
    let mut g = Grants::default();
    let (home, cfg) = (home(), config_home());
    for d in KnownDir::ALL {
        let dir = match (&home, &cfg) {
            (Some(h), Some(c)) => policy::user_dir(h, c, d),
            _ => None,
        };
        let Some(dir) = dir else { continue };
        let list = match report.get(Key::Folder(d)).value {
            Value::ReadWrite => &mut g.folders,
            Value::ReadOnly => &mut g.read_only_folders,
            _ => continue,
        };
        let _ = std::fs::create_dir_all(&dir);
        list.push((dir, d.name().to_owned()));
    }
    if report.get(Key::Developer).value == Value::Allow
        && let Some(home) = &home
    {
        let projects = home.join("Projects");
        let _ = std::fs::create_dir_all(&projects);
        g.folders.push((projects, "Projects".into()));
        let id = bundle.info.id.as_str();
        if let Err(e) = data_dir(id).and_then(|data| Ok(tools::start_in_projects(&data, id)?)) {
            eprintln!("iliada-run: {id} does not start in Projects: {e:#}");
        }
        if tier == IsolationTier::Namespace {
            let made = data_dir(bundle.info.id.as_str()).and_then(|data| {
                let base = iliada_sandbox::appdir::host_files(&data);
                Ok(tools::prepare(&base, &tools::program_folders(home))?)
            });
            match made {
                Ok(folder) => g.tools = Some(folder),
                Err(e) => eprintln!("iliada-run: {} runs without git and other tools: {e:#}", bundle.info.id),
            }
        }
    }
    g.camera = report.get(Key::Camera).value == Value::Allow;
    // Playing and recording go through the same sound server.
    if report.get(Key::Sound).value == Value::Allow || report.get(Key::Microphone).value == Value::Allow {
        g.sound = sound_sockets();
    }
    let network = if report.get(Key::Network).value == Value::Allow { NetworkPolicy::Nat } else { NetworkPolicy::None };
    (g, network)
}

/// A Search extension's private, writable folder: its home in the sandbox,
/// apart from the app's own data (an extension may also be an app).
fn extension_cache(app: &str) -> Result<PathBuf> {
    let base = match std::env::var_os("XDG_CACHE_HOME") {
        Some(x) => PathBuf::from(x),
        None => home().context("HOME is not set")?.join(".cache"),
    };
    Ok(base.join("iliada/search-extensions").join(app))
}

/// Run a Search extension. Always the namespace tier (a micro-VM would take
/// too long to answer a keystroke), and none of what an app may be given:
/// no display (so no clipboard or screen), no sound, camera, folders,
/// accessibility or D-Bus, and no broker to ask for any of them. Only
/// stdin and stdout, which are the search service's pipe to it, and the
/// internet when the bundle declares it and the permissions files allow it.
/// Nobody is ever asked anything: an undecided answer means no.
async fn run_search_extension(host: &HostIsolationConfig, target: &str) -> Result<()> {
    let bundle = find_bundle(target)?;
    let id = bundle.info.id.as_str().to_owned();
    anyhow::ensure!(bundle.info.search.is_some(), "{id} is not a Search extension (no [search] in its Info.toml)");
    if let Some(why) = bundle.wrong_processor() {
        bail!("{why}");
    }
    let choices = iliada_bundle::search::Choices::default_path()
        .map(|p| iliada_bundle::search::Choices::load(&p))
        .unwrap_or_default();
    if choices.extensions.get(&id).is_some_and(|c| !c.enabled) {
        bail!("the Search extension {id} is turned off in Settings");
    }
    let facts = AppFacts::from_bundle(&bundle, IsolationTier::Namespace);
    let network = if Policy::load().report(&facts).get(Key::Network).value == Value::Allow {
        NetworkPolicy::Nat
    } else {
        NetworkPolicy::None
    };
    let cache = extension_cache(&id)?;
    std::fs::create_dir_all(&cache).with_context(|| format!("creating {}", cache.display()))?;
    let mut spec = SandboxSpec::from_bundle(&bundle, host, network, cache)?;
    spec.broker = false;
    spec.args = bundle.info.args.clone();
    spec.env.extend(own_env(&bundle.info.env));
    let backend = backend_for(IsolationTier::Namespace, host);
    let mut handle = backend.launch(&spec).await?;
    let code = handle.wait().await?.unwrap_or(1);
    std::process::exit(code);
}

/// `file://` URLs become plain paths. Spaces and Greek letters are encoded
/// in them ("two%20words.pdf").
fn plain_path(arg: String) -> String {
    let Some(path) = arg.strip_prefix("file://") else { return arg };
    if Path::new(path).exists() { path.to_owned() } else { iliada_bundle::trash::percent_decode(path) }
}

/// VS Code and the editors made from it take a link of theirs (`vscode:`,
/// from a sign-in page) only after a word that says so.
fn say_it_is_a_link(args: &mut Vec<String>) {
    let theirs = |a: &String| ["vscode:", "cursor:"].iter().any(|s| a.starts_with(s));
    if let Some(at) = args.iter().position(theirs) {
        args.insert(at, "--open-url".into());
    }
}

/// The files opened, as the app sees them: those in a folder it may change
/// by the folder's place in its home, so a copy that is open finds them too.
/// The others stay in `files`, to be let in one by one.
fn as_the_app_sees(args: Vec<String>, files: &mut Vec<PathBuf>, grants: &Grants) -> Vec<String> {
    args.into_iter()
        .map(|a| {
            let path = PathBuf::from(&a);
            let Some(at) = files.iter().position(|f| *f == path) else { return a };
            let Some(seen) = together::seen_as(&path, &grants.folders) else { return a };
            files.remove(at);
            seen.to_string_lossy().into_owned()
        })
        .collect()
}

/// Arguments that are files the user opened (absolute paths that exist): the
/// app gets exactly those. System paths never.
fn opened_files(args: &[String]) -> Vec<PathBuf> {
    args.iter()
        .filter_map(|a| {
            let p = PathBuf::from(a);
            let system = ["/nix", "/proc", "/sys", "/dev", "/run", "/etc", "/boot", "/Applications"];
            (p.is_absolute() && p.exists() && !system.iter().any(|s| p.starts_with(s))).then_some(p)
        })
        .collect()
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut config = PathBuf::from(HostIsolationConfig::DEFAULT_PATH);
    if args.first().map(String::as_str) == Some("--config") {
        if args.len() < 2 {
            usage();
        }
        config = PathBuf::from(args.remove(1));
        args.remove(0);
    }
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        usage();
    }
    if args[0] == "--search-extension" {
        let Some(target) = args.get(1) else { usage() };
        let host = HostIsolationConfig::load(&config)?;
        return run_search_extension(&host, target).await;
    }
    let target = args.remove(0);
    if args.first().map(String::as_str) == Some("--") {
        args.remove(0);
    }

    let host = HostIsolationConfig::load(&config)?;
    let bundle = find_bundle(&target)?;
    if let Some(why) = bundle.wrong_processor() {
        // Started from the desktop there is no terminal: say it in a window.
        if wayland_socket().is_some() {
            let mut cmd = std::process::Command::new("iliada-prompt");
            cmd.args(["--app", &bundle.info.name, "--notice", &why]);
            if let Some(icon) = iliada_bundle::desktop_icon(&bundle, Path::new(iliada_bundle::DESKTOP_EXPORT)) {
                cmd.arg("--icon").arg(icon);
            }
            let _ = cmd.status();
        }
        bail!("{why}");
    }
    // The app's own setting (or the user's "Extra isolation" for it), unless
    // High security mode puts every app in a VM.
    let mut tier = tier_for(&bundle, &host);
    if tier == IsolationTier::MicroVm && !CloudHypervisorBackend::available(&host) {
        eprintln!(
            "iliada-run: micro-VMs are not available on this computer; running {} in its sandbox",
            bundle.info.id
        );
        tier = IsolationTier::Namespace;
    }
    // Only apps that declare a network (shown in agora before installing)
    // get one, unless the person or the computer's limits say no.
    let (granted, network) = grants(&bundle, tier);
    let data = data_dir(bundle.info.id.as_str())?;
    // The usual folders of a home, so apps that create only the last level
    // (gnome-sudoku's ~/.local/share/gnome-sudoku) can save.
    std::fs::create_dir_all(&data).with_context(|| format!("creating {}", data.display()))?;
    for d in [".config", ".cache", ".local/share", ".local/state"] {
        let _ = Folder::make(&data, d);
    }
    let mut spec = SandboxSpec::from_bundle(&bundle, &host, network, data)?;
    // The app's own display socket, so COSMIC knows it is sandboxed (no
    // clipboard watching, screen capture or drawing over other windows).
    let secure = wayland_socket().and_then(|d| secure_display(&d, bundle.info.id.as_str()));
    spec.display = match &secure {
        Some(s) => Some(s.path().to_owned()),
        None => wayland_socket(),
    };
    let mut args: Vec<String> = args.into_iter().map(plain_path).collect();
    say_it_is_a_link(&mut args);
    spec.files = opened_files(&args);
    // With its window open, a second start hands the link or the document
    // over to it. (A micro-VM is one computer each.)
    let mut copies = None;
    if tier == IsolationTier::Namespace
        && spec.display.is_some()
        && let Some(run) = runtime_dir()
    {
        args = as_the_app_sees(args, &mut spec.files, &granted);
        let tmp = iliada_sandbox::appdir::host_files(&spec.data_dir).join("tmp");
        let rights = together::rights(&granted, network);
        match Together::join(&run, &tmp, bundle.info.id.as_str(), &rights, spec.files.is_empty()) {
            Ok(joined) => copies = joined,
            Err(e) => eprintln!("iliada-run: {} runs apart from its other copies: {e:#}", bundle.info.id),
        }
    }
    spec.together = copies.as_ref().map(|c| Shared { tmp: c.tmp.clone(), bus: c.bus.clone() });
    spec.args = bundle.info.args.iter().cloned().chain(args).collect();
    // Everyday Chrome must describe its page, or Homer can only see the frame.
    // It asks the desktop portal whether it is dark, and apps cannot reach
    // that. Light or dark chosen in Chrome itself still wins.
    if chromium_app(bundle.info.id.as_str())
        && iliada_sandbox::look::Look::for_session().is_some_and(|l| l.dark)
        && !spec.args.iter().any(|a| a == "--force-dark-mode")
    {
        spec.args.insert(0, "--force-dark-mode".into());
    }
    if chromium_app(bundle.info.id.as_str()) && !spec.args.iter().any(|a| a == "--force-renderer-accessibility") {
        spec.args.insert(0, "--force-renderer-accessibility".into());
    }
    spec.grants = granted;
    // The links it opens go to the person's browser.
    let links =
        runtime_dir().filter(|_| network == NetworkPolicy::Nat && tier == IsolationTier::Namespace).and_then(|run| {
            iliada_sandbox::links::start(&run, |link| {
                // Its own thread, so none waits for the browser to close.
                let link = link.to_owned();
                std::thread::spawn(move || std::process::Command::new("xdg-open").arg(link).status());
            })
            .inspect_err(|e| eprintln!("iliada-run: links in this app will not open: {e}"))
            .ok()
        });
    spec.grants.links = links.as_ref().map(|l| l.folder().to_owned());
    // Readable by screen readers and Homer, unless the person said no to
    // Homer using it (kept running until the app ends).
    let switch = bundle.info.env.get(iliada_sandbox::a11y::SWITCH).map(String::as_str);
    let _a11y = match (&spec.display, std::env::var_os("XDG_RUNTIME_DIR")) {
        (Some(_), Some(run))
            if tier == IsolationTier::Namespace
                && iliada_sandbox::a11y::wanted(bundle.info.id.as_str())
                && iliada_sandbox::a11y::is_for(switch, iliada_sandbox::a11y::screen_reader) =>
        {
            iliada_sandbox::a11y::start(std::path::Path::new(&run), bundle.info.id.as_str(), &bundle.info.name)
        }
        _ => None,
    };
    spec.grants.a11y = _a11y.as_ref().map(|p| p.socket.clone());
    // The person's own browser, for the "Homer for Iliada" extension.
    if spec.display.is_some()
        && tier == IsolationTier::Namespace
        && iliada_sandbox::a11y::wanted(&format!("browser:{}", bundle.info.id))
        && let Some(run) = runtime_dir()
        && let Ok(me) = std::env::current_exe()
    {
        let bridge = me.with_file_name("iliada-browser-bridge");
        let id = bundle.info.id.as_str();
        let crx = me.with_file_name("../share/iliada/homer.crx").canonicalize().ok();
        let add = crx.as_deref().filter(|_| iliada_sandbox::a11y::allowed(&format!("browser:{id}")));
        match iliada_sandbox::browser::prepare(&run, &spec.data_dir, id, &bundle.info.name, &bridge, add) {
            Ok(line) => spec.grants.homer_line = line,
            Err(e) => eprintln!("iliada-run: Homer cannot reach {id}: {e}"),
        }
    }
    spec.env.extend(own_env(&bundle.info.env));
    // Search (and anyone else who started this app) may have asked the
    // compositor to bring the new window forward. The sandbox starts empty,
    // so the token has to be copied in.
    if let Some(token) = std::env::var("XDG_ACTIVATION_TOKEN").ok().filter(|t| !t.is_empty()) {
        spec.env.push(("XDG_ACTIVATION_TOKEN".into(), token));
    }

    let backend = backend_for(tier, &host);
    let shown = wayland_socket()
        .filter(|_| bundle.has_windows())
        .map(|display| iliada_sandbox::shown::watch(&display, bundle.window_names(), AT_ONCE));
    let started = std::time::Instant::now();
    let mut handle = match backend.launch(&spec).await {
        Ok(h) => h,
        Err(e) => {
            say_it_closed(&bundle);
            return Err(e);
        }
    };
    let code = handle.wait().await?;
    if failed_at_once(code, started.elapsed()) && !shown.is_some_and(|s| s.any()) {
        say_it_closed(&bundle);
    }
    let code = code.unwrap_or(1);
    // Closes the app's display socket (exit skips destructors).
    drop(secure);
    drop(_a11y);
    drop(copies);
    drop(links);
    std::process::exit(code);
}

/// What the app's `Info.toml` sets for it. Not the accessibility switch: Qt only
/// looks whether it is there, so "0" would turn it on too.
fn own_env(env: &std::collections::BTreeMap<String, String>) -> Vec<(String, String)> {
    env.iter().filter(|(k, _)| *k != iliada_sandbox::a11y::SWITCH).map(|(k, v)| (k.clone(), v.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_accessibility_switch_does_not_reach_the_app_as_it_is() {
        let env = [(iliada_sandbox::a11y::SWITCH, "0"), ("LANG", "C")].map(|(k, v)| (k.to_owned(), v.to_owned()));
        assert_eq!(own_env(&env.into()), [("LANG".to_owned(), "C".to_owned())]);
    }

    #[test]
    fn a_question_goes_away_with_its_app() {
        let start = |script: &str| std::process::Command::new("sh").args(["-c", script]).spawn().unwrap();
        // Answered.
        let answer = answer_while(&mut start("exit 1"), || true).unwrap().unwrap();
        assert_eq!(answer.code(), Some(1));
        // Removed: the question is closed, long before it would end.
        let mut window = start("exec sleep 60");
        assert!(answer_while(&mut window, || false).is_none());
        assert!(window.try_wait().unwrap().is_some());
        // Only being updated: missing for a moment.
        let looks = std::cell::Cell::new(0);
        let there = || looks.replace(looks.get() + 1) != 1;
        assert!(answer_while(&mut start("sleep 1"), there).is_some());
    }

    #[test]
    fn an_app_that_never_opened_is_told_apart() {
        let soon = std::time::Duration::from_secs(1);
        assert!(failed_at_once(Some(1), soon));
        assert!(failed_at_once(Some(139), soon), "it crashed");
        assert!(!failed_at_once(Some(0), soon), "it handed over to its open window");
        assert!(!failed_at_once(Some(143), soon), "it was told to end");
        assert!(!failed_at_once(None, soon));
        assert!(!failed_at_once(Some(1), std::time::Duration::from_secs(60)), "it was open for a while");
    }

    #[test]
    fn a_sign_in_page_leads_back_to_the_editor() {
        let mut link = vec!["vscode://vscode.github-authentication/did-authenticate?code=1".to_owned()];
        say_it_is_a_link(&mut link);
        assert_eq!(link[0], "--open-url");
        assert_eq!(link.len(), 2);
        let mut others = vec!["https://example.org".to_owned(), "/home/a/b.txt".to_owned()];
        say_it_is_a_link(&mut others);
        assert_eq!(others.len(), 2);
    }

    #[test]
    fn opened_files_get_the_names_the_app_knows() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let docs = home.join("Documents");
        std::fs::create_dir(&docs).unwrap();
        for f in ["Documents/two words.rtf", "Documents/100%25.rtf", "other.rtf"] {
            std::fs::write(home.join(f), "x").unwrap();
        }
        let grants = Grants { folders: vec![(docs.clone(), "Documents".into())], ..Grants::default() };
        let args: Vec<String> = [
            format!("file://{}/two%20words.rtf", docs.display()),
            format!("{}/100%25.rtf", docs.display()),
            format!("{}/other.rtf", home.display()),
            "https://example.org/?q=two%20words".into(),
            "--writer".into(),
        ]
        .map(plain_path)
        .into();
        let mut files = opened_files(&args);
        assert_eq!(files.len(), 3);
        let seen = as_the_app_sees(args, &mut files, &grants);
        assert_eq!(
            seen,
            [
                "/home/app/Documents/two words.rtf",
                "/home/app/Documents/100%25.rtf",
                &format!("{}/other.rtf", home.display()),
                "https://example.org/?q=two%20words",
                "--writer",
            ]
        );
        // Only what it cannot see already is let in on its own.
        assert_eq!(files, [home.join("other.rtf")]);
    }
}
