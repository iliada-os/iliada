//! Tier 1: bubblewrap namespace sandbox.
//!
//! bubblewrap starts from an empty tmpfs root; the app's world is assembled
//! from binds:
//!
//! | Path in sandbox | Source | Mode |
//! |---|---|---|
//! | `/usr`, `/opt`, `/etc/*`, … | bundle `Contents/Root/*` | ro |
//! | `/lib64`, `/lib` | runtime base `lib/` (ELF loader, glibc) | ro |
//! | `/run/iliada/runtime` | runtime base (fonts, Mesa, Wayland client libs, …) | ro |
//! | `/app/lib` | bundle `Contents/Libraries` | ro |
//! | `/nix/store` | host store (runtime base symlinks resolve here; immutable) | ro |
//! | `/home/app` | the app's private data directory | **rw** |
//! | `/tmp` | fresh tmpfs | rw |
//! | `/run/user/app/wayland-0` | host Wayland socket (GUI apps only) | socket |
//! | `/run/iliada/broker.sock` | the app's broker socket | socket |
//! | `/etc/fonts`, `/run/host/share/icons`, `/dev/dri`, `/run/opengl-driver` | host fonts, icons, GPU | ro |
//!
//! All namespaces are unshared (no network unless the policy grants NAT),
//! all capabilities are dropped, and the environment is cleared. The app sees
//! no host home directory, no other apps, and no D-Bus session bus. Phase 2
//! adds a seccomp filter and a filtered D-Bus proxy for portals.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Context, Result};
use async_trait::async_trait;
use iliada_bundle::IsolationTier;
use iliada_ipc::transport;
use iliada_types::AppId;
use tokio::process::{Child, Command};

use crate::appdir::{self, Folder};
use crate::links::GUEST_LINKS;
use crate::look::{self, Look};
use crate::together::GUEST_BUS;
use crate::tools::GUEST_TOOLS;
use crate::{HostIsolationConfig, IsolationBackend, NetworkPolicy, SandboxHandle, SandboxSpec};

pub const GUEST_BROKER_SOCKET: &str = "/run/iliada/broker.sock";
pub const GUEST_RUNTIME_DIR: &str = "/run/iliada/runtime";
const GUEST_XDG_RUNTIME_DIR: &str = "/run/user/app";

/// Host paths that make GUI apps usable; each is bound only if it exists.
#[derive(Debug, Clone)]
pub struct HostDesktop {
    pub fonts: PathBuf,
    pub icons: PathBuf,
    /// shared-mime-info database (GTK 3 needs it to recognise image formats).
    pub mime: PathBuf,
    /// What the desktop's settings are called (compiled GSettings schemas).
    /// Many apps come without it, and then can't read that it is dark.
    pub schemas: PathBuf,
    pub opengl_driver: PathBuf,
    /// The web sites' certificates this computer trusts.
    pub certificates: PathBuf,
    /// The person's language; without it apps run in `C.UTF-8` (English).
    pub locale: Option<HostLocale>,
    /// Dark or light and the window buttons' side, for GTK apps.
    pub look: Option<Look>,
    /// Building the sandbox inside an app's VM: it sees only the app's own
    /// folder, so the files Iliada shows the app are in there.
    pub in_vm: bool,
}

/// The person's language, for apps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostLocale {
    /// The session's `LANG`, as `el_GR.UTF-8`.
    pub lang: String,
    /// The system's compiled locales (`LOCALE_ARCHIVE`, in the Nix store).
    /// Apps have none of their own, and their C library is Iliada's
    /// runtime one, which reads this.
    pub archive: PathBuf,
}

impl Default for HostDesktop {
    fn default() -> Self {
        Self {
            fonts: "/etc/fonts".into(),
            icons: "/run/current-system/sw/share/icons".into(),
            mime: "/run/current-system/sw/share/mime".into(),
            schemas: "/run/current-system/sw/share/iliada/app-schemas".into(),
            opengl_driver: "/run/opengl-driver".into(),
            certificates: "/etc/ssl/certs".into(),
            locale: None,
            look: None,
            in_vm: false,
        }
    }
}

impl HostDesktop {
    /// The defaults, in the language of the session starting the app.
    pub fn for_session() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let lang = ["LC_ALL", "LANG"].into_iter().find_map(var).filter(|l| languages(l).is_some());
        let archive = var("LOCALE_ARCHIVE").and_then(|a| std::fs::canonicalize(a).ok());
        let locale = lang.zip(archive).map(|(lang, archive)| HostLocale { lang, archive });
        Self { locale, look: Look::for_session(), ..Self::default() }
    }
}

/// Where an app finds the system's compiled locales.
const GUEST_LOCALE_ARCHIVE: &str = "/run/iliada/locale-archive";

/// `LANGUAGE` for a locale: `el_GR.UTF-8` gives `el_GR:el`; the C locale
/// none (the apps' own language is English already).
pub fn languages(locale: &str) -> Option<String> {
    let name = locale.split(['.', '@']).next().unwrap_or_default();
    if name.is_empty() || name == "C" || name == "POSIX" {
        return None;
    }
    Some(match name.split_once('_') {
        Some((lang, _)) => format!("{name}:{lang}"),
        None => name.to_owned(),
    })
}

/// GNU multiarch triplet of the machine we run on.
pub fn host_triplet() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "aarch64-linux-gnu",
        "x86" => "i386-linux-gnu",
        "riscv64" => "riscv64-linux-gnu",
        _ => "x86_64-linux-gnu",
    }
}

/// Build the full bubblewrap argument vector (everything after `bwrap`).
pub fn bwrap_args(spec: &SandboxSpec, host: &HostIsolationConfig, desktop: &HostDesktop) -> Vec<String> {
    let mut a = bwrap_prefix(spec, host, desktop);
    a.push(format!("/{}", spec.entry));
    a.extend(spec.args.iter().cloned());
    a
}

/// Everything up to and including `--`; the program and its arguments follow.
fn bwrap_prefix(spec: &SandboxSpec, host: &HostIsolationConfig, desktop: &HostDesktop) -> Vec<String> {
    let contents = spec.bundle.join("Contents");
    let root = contents.join("Root");
    let p = |x: &Path| x.display().to_string();
    let mut a: Vec<String> = Vec::new();
    let mut push = |items: &[&str]| a.extend(items.iter().map(|s| (*s).to_owned()));

    push(&["--unshare-all"]);
    if spec.network == NetworkPolicy::Nat {
        push(&["--share-net"]);
    }
    push(&["--die-with-parent", "--new-session", "--cap-drop", "ALL", "--clearenv"]);

    // The upstream FHS tree, one top-level entry at a time so the runtime
    // base can supply /lib and /lib64 (the ELF loader) alongside it.
    let (mut has_lib, mut has_bin) = (false, false);
    let extensions = spec.grants.homer_line.as_ref().and_then(|line| {
        let inside = PathBuf::from(crate::browser::extensions_folder(spec.app_id.as_str())?);
        Some((inside, line.join("extensions")))
    });
    let env_tool = spec.grants.tools.as_ref().map(|t| t.join("env")).filter(|_| !root.join("usr/bin/env").exists());
    for name in top_level_entries(&root) {
        match name.as_str() {
            "lib" | "lib64" => has_lib = true,
            "bin" => has_bin = true,
            "etc" | "run" | "proc" | "dev" | "tmp" | "home" | "app" | "nix" => continue,
            _ => {}
        }
        // The folder of a browser's extensions goes inside one of these, which
        // cannot be written to: that one is put together from its parts.
        match &extensions {
            Some((inside, _)) if inside.starts_with(&name) => bind_around(&root, inside, &mut push),
            // Scripts start with "#!/usr/bin/env bash".
            _ if name == "usr" && env_tool.is_some() => bind_around(&root, Path::new("usr/bin/env"), &mut push),
            _ => push(&["--ro-bind", &p(&root.join(&name)), &format!("/{name}")]),
        }
    }
    if let Some((inside, from)) = &extensions {
        push(&["--ro-bind", &p(from), &format!("/{}", inside.display())]);
    }
    if let Some(env) = &env_tool {
        push(&["--ro-bind", &p(env), "/usr/bin/env"]);
    }
    // /etc is composed: upstream entries plus host fonts.
    push(&["--dir", "/etc"]);
    for name in top_level_entries(&root.join("etc")) {
        let replaced = name == "fonts" || (name == "ssl" && spec.network == NetworkPolicy::Nat);
        if !replaced {
            push(&["--ro-bind", &p(&root.join("etc").join(&name)), &format!("/etc/{name}")]);
        }
    }
    push(&["--ro-bind-try", &p(&desktop.fonts), "/etc/fonts"]);
    // Who "the user" is, for programs that look it up (getpwuid): one entry,
    // the app's own user, at /home/app. Written by `write_identity`.
    let shown = if desktop.in_vm { spec.data_dir.clone() } else { appdir::host_files(&spec.data_dir) };
    let id = identity_dir(&shown);
    push(&["--ro-bind-try", &p(&id.join("passwd")), "/etc/passwd"]);
    push(&["--ro-bind-try", &p(&id.join("group")), "/etc/group"]);
    push(&["--ro-bind-try", &p(&id.join("machine-id")), "/etc/machine-id"]);
    if desktop.look.is_some() && spec.display.is_some() {
        let look = Look::dir(&shown);
        push(&["--ro-bind-try", &p(&look.join("config")), look::GUEST_CONFIG]);
        push(&["--setenv", "XDG_CONFIG_DIRS", &format!("{}:/etc/xdg", look::GUEST_CONFIG)]);
        // GLib keeps an app's own settings in its data folder, over these
        // defaults. (An app that brings this folder has it read-only.)
        if !root.join("etc/glib-2.0").exists() {
            push(&["--ro-bind-try", &p(&look.join("defaults")), look::GUEST_DEFAULTS]);
        }
        push(&["--setenv", "GSETTINGS_BACKEND", "keyfile"]);
        // libadwaita asks only the portal, which apps cannot reach, unless
        // it is told to read these settings.
        push(&["--setenv", "ADW_DISABLE_PORTAL", "1"]);
    }
    if spec.network == NetworkPolicy::Nat {
        // Name resolution and TLS roots from the host, read-only.
        for f in ["resolv.conf", "hosts"] {
            push(&["--ro-bind-try", &format!("/etc/{f}"), &format!("/etc/{f}")]);
        }
        // The files themselves: in /etc they are links to a place the app
        // doesn't have, and it trusted no web site.
        for f in ["ca-certificates.crt", "ca-bundle.crt"] {
            if let Ok(real) = desktop.certificates.join(f).canonicalize() {
                push(&["--ro-bind-try", &p(&real), &format!("/etc/ssl/certs/{f}")]);
            }
        }
    }

    let runtime = &host.runtime_dir;
    push(&["--ro-bind", "/nix/store", "/nix/store"]);
    push(&["--ro-bind", &p(runtime), GUEST_RUNTIME_DIR]);
    if !has_lib {
        push(&["--ro-bind", &p(&runtime.join("lib")), "/lib64"]);
        push(&["--ro-bind", &p(&runtime.join("lib")), "/lib"]);
    }
    if !has_bin {
        // A shell and core utilities for the app's own launcher scripts.
        push(&["--ro-bind-try", &p(&runtime.join("bin")), "/bin"]);
    }
    push(&["--ro-bind", &p(&contents.join("Libraries")), "/app/lib"]);
    push(&["--bind", &p(&spec.data_dir), "/home/app"]);
    push(&["--proc", "/proc", "--dev", "/dev"]);
    match &spec.together {
        Some(shared) => push(&["--bind", &p(&shared.tmp), "/tmp"]),
        None => push(&["--tmpfs", "/tmp"]),
    }
    push(&["--perms", "0700", "--dir", GUEST_XDG_RUNTIME_DIR]);
    if let Some(bus) = spec.together.as_ref().and_then(|s| s.bus.as_ref()) {
        push(&["--ro-bind", &p(bus), GUEST_BUS]);
        push(&["--setenv", "DBUS_SESSION_BUS_ADDRESS", &format!("unix:path={GUEST_BUS}")]);
    }
    // bwrap's "-try" skips only a missing source: a socket folder this user
    // may not enter (not in iliada-sandbox) would stop the app from starting.
    let broker = transport::broker_socket(&host.socket_dir, &spec.app_id);
    if spec.broker && !std::fs::metadata(&broker).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) {
        push(&["--ro-bind-try", &p(&broker), GUEST_BROKER_SOCKET]);
    }

    if let Some(wayland) = &spec.display {
        push(&["--ro-bind", &p(wayland), &format!("{GUEST_XDG_RUNTIME_DIR}/wayland-0")]);
        push(&["--setenv", "WAYLAND_DISPLAY", "wayland-0"]);
        push(&["--dev-bind-try", "/dev/dri", "/dev/dri"]);
        push(&["--ro-bind-try", &p(&desktop.opengl_driver), "/run/opengl-driver"]);
        push(&["--ro-bind-try", &p(&desktop.icons), "/run/host/share/icons"]);
        push(&["--ro-bind-try", &p(&desktop.mime), "/run/host/share/mime"]);
        push(&["--ro-bind-try", &p(&desktop.schemas), "/run/host/share/glib-2.0/schemas"]);
        push(&["--setenv", "QT_QPA_PLATFORM", "wayland"]);
        push(&["--setenv", "__EGL_VENDOR_LIBRARY_DIRS", "/run/opengl-driver/share/glvnd/egl_vendor.d"]);
    }

    // What the user allowed (permission prompts, Settings → Privacy).
    for (host_dir, name) in &spec.grants.folders {
        push(&["--bind", &p(host_dir), &format!("/home/app/{name}")]);
    }
    for (host_dir, name) in &spec.grants.read_only_folders {
        push(&["--ro-bind", &p(host_dir), &format!("/home/app/{name}")]);
    }
    if spec.grants.camera {
        for dev in video_devices() {
            push(&["--dev-bind", &dev, &dev]);
        }
    }
    if let Some(sound) = &spec.grants.sound {
        if let Some(pw) = &sound.pipewire {
            push(&["--ro-bind", &p(pw), &format!("{GUEST_XDG_RUNTIME_DIR}/pipewire-0")]);
        }
        if let Some(pulse) = &sound.pulse {
            let guest = format!("{GUEST_XDG_RUNTIME_DIR}/pulse/native");
            push(&["--ro-bind", &p(pulse), &guest]);
            push(&["--setenv", "PULSE_SERVER", &format!("unix:{guest}")]);
        }
    }
    if spec.display.is_some()
        && let Some(bus) = &spec.grants.a11y
    {
        push(&["--ro-bind", &p(bus), crate::a11y::GUEST_SOCKET]);
        for (k, v) in crate::a11y::env() {
            push(&["--setenv", &k, &v]);
        }
    }
    if let Some(line) = &spec.grants.homer_line {
        push(&["--ro-bind", &p(line), crate::browser::GUEST_LINE]);
    }
    if let Some(tools) = &spec.grants.tools {
        push(&["--ro-bind", &p(tools), GUEST_TOOLS]);
        push(&["--setenv", "SHELL", &format!("{GUEST_TOOLS}/bash")]);
    }
    if let Some(links) = &spec.grants.links {
        push(&["--ro-bind", &p(links), GUEST_LINKS]);
    }
    // Files opened with the app: exactly those, at their own paths.
    for f in &spec.files {
        let source = spec.file_sources.get(f).unwrap_or(f);
        push(&["--bind", &p(source), &p(f)]);
    }

    let lang = desktop.locale.as_ref().map_or("C.UTF-8", |l| l.lang.as_str());
    let triplet = host_triplet();
    let ld_path = format!("/app/lib:/usr/lib/{triplet}:/usr/lib:{GUEST_RUNTIME_DIR}/lib");
    let mut path = String::from("/usr/bin:/bin");
    let mut data = String::from("/usr/share:/run/host/share");
    if spec.grants.tools.is_some() {
        path = format!("/usr/bin:{GUEST_TOOLS}:/bin");
    }
    if spec.grants.links.is_some() {
        path = format!("{GUEST_LINKS}/bin:{path}");
        data = format!("{GUEST_LINKS}/share:{data}");
    }
    let env: [(&str, &str); 9] = [
        ("HOME", "/home/app"),
        ("XDG_RUNTIME_DIR", GUEST_XDG_RUNTIME_DIR),
        ("XDG_DATA_DIRS", &data),
        ("GSETTINGS_SCHEMA_DIR", "/usr/share/glib-2.0/schemas"),
        ("LD_LIBRARY_PATH", &ld_path),
        ("PATH", &path),
        ("LANG", lang),
        ("ILIADA_BROKER", GUEST_BROKER_SOCKET),
        ("ILIADA_APP_ID", spec.app_id.as_str()),
    ];
    for (k, v) in env {
        if k == "ILIADA_BROKER" && !spec.broker {
            continue;
        }
        push(&["--setenv", k, v]);
    }
    if let Some(locale) = &desktop.locale {
        push(&["--ro-bind", &p(&locale.archive), GUEST_LOCALE_ARCHIVE]);
        push(&["--setenv", "LOCALE_ARCHIVE", GUEST_LOCALE_ARCHIVE]);
        if let Some(language) = languages(&locale.lang) {
            push(&["--setenv", "LANGUAGE", &language]);
        }
    }
    for (k, v) in &spec.env {
        push(&["--setenv", k, v]);
    }
    push(&["--"]);
    a
}

/// Binds everything on the way to `inside` and beside it, but not `inside`
/// itself: whatever is bound there next, a file or a folder, makes its place.
fn bind_around(root: &Path, inside: &Path, push: &mut impl FnMut(&[&str])) {
    let mut at = PathBuf::new();
    let mut parts = inside.components().peekable();
    while let Some(part) = parts.next() {
        at.push(part);
        let Some(next) = parts.peek() else { break };
        push(&["--dir", &format!("/{}", at.display())]);
        for name in top_level_entries(&root.join(&at)) {
            if next.as_os_str() != name.as_str() {
                let one = at.join(&name);
                let (from, to) = (root.join(&one), format!("/{}", one.display()));
                // A link points to a place inside the sandbox.
                match std::fs::read_link(&from) {
                    Ok(target) => push(&["--symlink", &target.display().to_string(), &to]),
                    Err(_) => push(&["--ro-bind", &from.display().to_string(), &to]),
                }
            }
        }
    }
}

fn identity_dir(base: &Path) -> PathBuf {
    base.join(".cache/iliada")
}

/// Write the app's `/etc/passwd` and `/etc/group`: its user (the owner of
/// its data directory) and nothing about the host's other accounts. `base`
/// is where Iliada keeps files for the app, or its own data in a VM.
pub fn write_identity(base: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(base)?;
    let dir = Folder::make(base, ".cache/iliada")?;
    dir.write("passwd", format!("app:x:{}:{}:App:/home/app:/bin/sh\n", m.uid(), m.gid()).as_bytes())?;
    dir.write("group", format!("app:x:{}:\n", m.gid()).as_bytes())?;
    // D-Bus ends a program where there is none (Viber). It is the same on
    // every computer with Iliada, so nobody is known by it.
    dir.write("machine-id", b"11ada11ada11ada11ada11ada11ada11\n")?;
    Ok(())
}

/// The camera devices present now.
fn video_devices() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("/dev")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("video") || n.starts_with("media"))
        .map(|n| format!("/dev/{n}"))
        .collect();
    v.sort();
    v
}

/// Sandboxed triggers.
///
/// Debian runs some generators at install time, as root (`postinst`
/// triggers). Iliada never runs app code outside the app's sandbox, so these
/// run *inside* it, on first launch and whenever the bundle changes. Their
/// output lives in the app's private data directory.
///
/// Currently: `gdk-pixbuf-query-loaders` (GTK 3 needs it to load any image,
/// including its own icons).
pub fn run_triggers(spec: &mut SandboxSpec, host: &HostIsolationConfig, desktop: &HostDesktop) -> Result<()> {
    let triplet = host_triplet();
    let rel = format!("usr/lib/{triplet}/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders");
    let tool = spec.bundle.join("Contents/Root").join(&rel);
    if !tool.is_file() {
        return Ok(());
    }
    let cache = spec.data_dir.join(".cache/iliada/gdk-pixbuf-loaders.cache");
    let stamp = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let bundle_time = stamp(&spec.bundle.join("Contents/Info.toml"));
    let fresh = matches!((stamp(&cache), bundle_time), (Some(c), Some(b)) if c >= b);
    if !fresh {
        let mut args = bwrap_prefix(spec, host, desktop);
        args.push(format!("/{rel}"));
        let out = std::process::Command::new(&host.bwrap)
            .args(&args)
            .stdin(Stdio::null())
            .output()
            .context("running gdk-pixbuf-query-loaders in the sandbox")?;
        if out.status.success() && !out.stdout.is_empty() {
            Folder::make(&spec.data_dir, ".cache/iliada")?.write("gdk-pixbuf-loaders.cache", &out.stdout)?;
        } else {
            tracing::warn!(app = %spec.app_id, "gdk-pixbuf-query-loaders failed; images may not load");
            return Ok(());
        }
    }
    spec.env.push(("GDK_PIXBUF_MODULE_FILE".into(), "/home/app/.cache/iliada/gdk-pixbuf-loaders.cache".into()));
    Ok(())
}

fn top_level_entries(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

#[derive(Debug)]
pub struct NamespaceBackend {
    host: HostIsolationConfig,
    desktop: HostDesktop,
}

impl NamespaceBackend {
    pub fn new(host: HostIsolationConfig) -> Self {
        Self { host, desktop: HostDesktop::for_session() }
    }
}

#[derive(Debug)]
struct NsHandle {
    app: AppId,
    child: Child,
}

#[async_trait]
impl IsolationBackend for NamespaceBackend {
    fn tier(&self) -> IsolationTier {
        IsolationTier::Namespace
    }
    async fn launch(&self, spec: &SandboxSpec) -> Result<Box<dyn SandboxHandle>> {
        anyhow::ensure!(cfg!(target_os = "linux"), "namespace sandboxes need Linux");
        tokio::fs::create_dir_all(&spec.data_dir).await?;
        let shown = appdir::host_files(&spec.data_dir);
        tokio::fs::create_dir_all(&shown).await?;
        write_identity(&shown)?;
        appdir::write_user_dirs(&spec.data_dir, spec.grants.folder_names())?;
        if let Some(look) = &self.desktop.look {
            look.write(&shown, &spec.bundle.join("Contents/Root"))?;
            if spec.display.is_some() {
                look.dress(&spec.data_dir, &shown, spec.app_id.as_str())?;
            }
        }
        let mut spec = spec.clone();
        run_triggers(&mut spec, &self.host, &self.desktop)?;
        let child = Command::new(&self.host.bwrap)
            .args(bwrap_args(&spec, &self.host, &self.desktop))
            .stdin(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .context("spawning bwrap")?;
        Ok(Box::new(NsHandle { app: spec.app_id.clone(), child }))
    }
}

#[async_trait]
impl SandboxHandle for NsHandle {
    fn app_id(&self) -> &AppId {
        &self.app
    }
    async fn stop(&mut self) -> Result<()> {
        self.child.kill().await.map_err(Into::into)
    }
    async fn wait(&mut self) -> Result<Option<i32>> {
        Ok(self.child.wait().await?.code())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(network: NetworkPolicy, display: bool) -> (tempfile::TempDir, SandboxSpec) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("jq.app/Contents/Root");
        std::fs::create_dir_all(root.join("usr/bin")).unwrap();
        std::fs::create_dir_all(root.join("etc/jq")).unwrap();
        std::fs::create_dir_all(root.join("etc/fonts")).unwrap();
        let spec = SandboxSpec {
            app_id: AppId::new("org.debian.jq").unwrap(),
            bundle: dir.path().join("jq.app"),
            entry: "usr/bin/jq".into(),
            data_dir: "/home/alice/.local/share/iliada/apps/org.debian.jq".into(),
            network,
            display: display.then(|| PathBuf::from("/run/user/1000/wayland-1")),
            env: vec![],
            vcpus: 1,
            memory_mib: 512,
            args: vec!["--version".into()],
            grants: Default::default(),
            files: vec![],
            file_sources: Default::default(),
            together: None,
            broker: true,
        };
        (dir, spec)
    }

    fn after<'a>(args: &'a [String], flag: &str, src: &str) -> Option<&'a str> {
        args.windows(3).find(|w| w[0] == flag && w[1] == src).map(|w| w[2].as_str())
    }

    #[test]
    fn a_place_is_made_inside_a_folder_that_cannot_change() {
        let t = tempfile::tempdir().unwrap();
        for f in ["opt/google/chrome/locales", "opt/google/other", "opt/more", "opt/google/chrome/extensions/old"] {
            std::fs::create_dir_all(t.path().join(f)).unwrap();
        }
        std::os::unix::fs::symlink("/usr/bin/x", t.path().join("opt/google/chrome/link")).unwrap();
        let mut got = Vec::new();
        bind_around(t.path(), Path::new("opt/google/chrome/extensions"), &mut |a: &[&str]| {
            got.push(format!("{} {}", a[0], a[a.len() - 1]));
        });
        assert_eq!(
            got,
            [
                "--dir /opt",
                "--ro-bind /opt/more",
                "--dir /opt/google",
                "--ro-bind /opt/google/other",
                "--dir /opt/google/chrome",
                "--symlink /opt/google/chrome/link",
                "--ro-bind /opt/google/chrome/locales",
            ]
        );
    }

    #[test]
    fn isolates_by_default() {
        let (dir, spec) = fixture(NetworkPolicy::None, false);
        let host = HostIsolationConfig::example();
        let a = bwrap_args(&spec, &host, &HostDesktop::default());
        let root = dir.path().join("jq.app/Contents/Root");
        assert_eq!(a[0], "--unshare-all");
        assert!(!a.contains(&"--share-net".to_string()));
        assert_eq!(after(&a, "--ro-bind", &root.join("usr").display().to_string()), Some("/usr"));
        assert_eq!(after(&a, "--ro-bind", &root.join("etc/jq").display().to_string()), Some("/etc/jq"));
        assert!(after(&a, "--ro-bind", &root.join("etc/fonts").display().to_string()).is_none(), "host fonts win");
        assert_eq!(after(&a, "--ro-bind", &host.runtime_dir.join("lib").display().to_string()), Some("/lib64"));
        assert_eq!(after(&a, "--ro-bind-try", &host.runtime_dir.join("bin").display().to_string()), Some("/bin"));
        assert_eq!(after(&a, "--bind", "/home/alice/.local/share/iliada/apps/org.debian.jq"), Some("/home/app"));
        assert_eq!(
            after(&a, "--ro-bind-try", "/run/iliada/sandbox/org.debian.jq.vsock_7000"),
            Some(GUEST_BROKER_SOCKET)
        );
        assert_eq!(&a[a.len() - 2..], ["/usr/bin/jq", "--version"]);
        // The only writable bind is the data dir, and no display without a socket.
        assert_eq!(a.iter().filter(|x| *x == "--bind").count(), 1);
        assert!(!a.iter().any(|x| x.contains("wayland")));
    }

    #[test]
    fn copies_of_an_app_share_only_a_folder_and_a_bus_of_their_own() {
        let (_dir, mut spec) = fixture(NetworkPolicy::None, true);
        let host = HostIsolationConfig::example();
        let alone = bwrap_args(&spec, &host, &HostDesktop::default());
        assert!(alone.windows(2).any(|w| w == ["--tmpfs", "/tmp"]));
        assert!(!alone.iter().any(|x| x.contains("DBUS_SESSION_BUS_ADDRESS")));
        spec.together = Some(crate::Shared { tmp: "/h/tmp".into(), bus: Some("/r/together/jq/bus".into()) });
        let a = bwrap_args(&spec, &host, &HostDesktop::default());
        assert!(!a.windows(2).any(|w| w == ["--tmpfs", "/tmp"]));
        assert_eq!(after(&a, "--bind", "/h/tmp"), Some("/tmp"));
        assert_eq!(after(&a, "--ro-bind", "/r/together/jq/bus"), Some(GUEST_BUS));
        assert_eq!(after(&a, "--setenv", "DBUS_SESSION_BUS_ADDRESS"), Some("unix:path=/run/user/app/bus"));
        // The desktop's own bus stays out.
        assert!(!a.iter().any(|x| x.starts_with("/run/user/1000/bus")));
    }

    #[test]
    fn an_app_that_writes_code_gets_projects_and_tools() {
        let (_dir, mut spec) = fixture(NetworkPolicy::None, true);
        let host = HostIsolationConfig::example();
        let args = |spec: &SandboxSpec| bwrap_args(spec, &host, &HostDesktop::default());
        assert_eq!(after(&args(&spec), "--setenv", "PATH"), Some("/usr/bin:/bin"));
        spec.grants.folders.push(("/home/alex/Projects".into(), "Projects".into()));
        spec.grants.tools = Some("/h/tools".into());
        let a = args(&spec);
        assert_eq!(after(&a, "--bind", "/home/alex/Projects"), Some("/home/app/Projects"));
        assert_eq!(after(&a, "--ro-bind", "/h/tools"), Some(GUEST_TOOLS));
        assert_eq!(after(&a, "--ro-bind", "/h/tools/env"), Some("/usr/bin/env"));
        // A folder in the file's place kept every editor from starting.
        assert!(!a.windows(2).any(|w| w == ["--dir", "/usr/bin/env"]), "{a:?}");
        assert_eq!(after(&a, "--setenv", "PATH"), Some("/usr/bin:/run/iliada/tools:/bin"));
        // The rest of the home stays closed.
        assert!(!a.iter().any(|x| x == "/home/alex"));
    }

    #[test]
    fn links_go_through_a_pipe() {
        let (_dir, mut spec) = fixture(NetworkPolicy::Nat, true);
        spec.grants.links = Some("/r/links/7".into());
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &HostDesktop::default());
        assert_eq!(after(&a, "--ro-bind", "/r/links/7"), Some(GUEST_LINKS));
        assert_eq!(after(&a, "--setenv", "PATH"), Some("/run/iliada/links/bin:/usr/bin:/bin"));
        assert_eq!(after(&a, "--setenv", "XDG_DATA_DIRS"), Some("/run/iliada/links/share:/usr/share:/run/host/share"));
    }

    #[test]
    fn certificates_are_there_and_not_links_to_nowhere() {
        // As on NixOS: a link in /etc to a file in the store.
        let t = tempfile::tempdir().unwrap();
        let here = t.path().canonicalize().unwrap();
        std::fs::write(here.join("store.crt"), "x").unwrap();
        std::fs::create_dir(here.join("certs")).unwrap();
        std::os::unix::fs::symlink(here.join("store.crt"), here.join("certs/ca-certificates.crt")).unwrap();
        let desktop = HostDesktop { certificates: here.join("certs"), ..HostDesktop::default() };
        let real = here.join("store.crt").display().to_string();
        let args = |network| bwrap_args(&fixture(network, false).1, &HostIsolationConfig::example(), &desktop);
        let online = args(NetworkPolicy::Nat);
        assert_eq!(after(&online, "--ro-bind-try", &real), Some("/etc/ssl/certs/ca-certificates.crt"));
        assert!(!online.iter().any(|x| x == "/etc/ssl"));
        assert!(!args(NetworkPolicy::None).contains(&real));
    }

    #[test]
    fn apps_speak_the_persons_language() {
        assert_eq!(languages("el_GR.UTF-8").as_deref(), Some("el_GR:el"));
        assert_eq!(languages("de_DE@euro").as_deref(), Some("de_DE:de"));
        assert_eq!(languages("C.UTF-8"), None);
        assert_eq!(languages("POSIX"), None);
        let (_dir, spec) = fixture(NetworkPolicy::None, false);
        let archive = PathBuf::from("/nix/store/x-glibc-locales/lib/locale/locale-archive");
        let locale = HostLocale { lang: "el_GR.UTF-8".into(), archive: archive.clone() };
        let greek = HostDesktop { locale: Some(locale), ..HostDesktop::default() };
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &greek);
        assert_eq!(after(&a, "--setenv", "LANG"), Some("el_GR.UTF-8"));
        assert_eq!(after(&a, "--setenv", "LANGUAGE"), Some("el_GR:el"));
        assert_eq!(after(&a, "--setenv", "LOCALE_ARCHIVE"), Some(GUEST_LOCALE_ARCHIVE));
        assert_eq!(after(&a, "--ro-bind", &archive.display().to_string()), Some(GUEST_LOCALE_ARCHIVE));
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &HostDesktop::default());
        assert_eq!(after(&a, "--setenv", "LANG"), Some("C.UTF-8"));
        assert!(after(&a, "--setenv", "LANGUAGE").is_none());
    }

    #[test]
    fn search_extensions_get_only_their_cache() {
        // What iliada-run builds for a Search extension: no display, no
        // grants, no broker, its cache folder as its home.
        let (_d, mut spec) = fixture(NetworkPolicy::None, false);
        spec.broker = false;
        spec.data_dir = "/home/alice/.cache/iliada/search-extensions/org.debian.jq".into();
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &HostDesktop::default());
        assert!(!a.iter().any(|x| x == GUEST_BROKER_SOCKET || x == "ILIADA_BROKER"), "no broker");
        assert!(!a.contains(&"--share-net".to_string()), "no network");
        assert!(!a.iter().any(|x| x.contains("wayland") || x.contains("pipewire") || x.contains("pulse")));
        assert!(!a.iter().any(|x| x.contains("/dev/video") || x.contains("/bus")), "no camera, no D-Bus");
        assert_eq!(after(&a, "--bind", "/home/alice/.cache/iliada/search-extensions/org.debian.jq"), Some("/home/app"));
        assert_eq!(a.iter().filter(|x| *x == "--bind").count(), 1, "the cache is the only writable folder");
        assert!(a.contains(&"--clearenv".to_string()) && a.contains(&"--die-with-parent".to_string()));
    }

    #[test]
    fn gui_apps_get_only_the_wayland_socket() {
        let (_d, spec) = fixture(NetworkPolicy::None, true);
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &HostDesktop::default());
        assert_eq!(after(&a, "--ro-bind", "/run/user/1000/wayland-1"), Some("/run/user/app/wayland-0"));
        assert!(!a.iter().any(|x| x.contains("/run/user/1000/bus")), "no host D-Bus session bus");
    }

    #[test]
    fn grants_add_folders_sound_and_opened_files() {
        let (_t, mut spec) = fixture(NetworkPolicy::None, true);
        spec.grants.folders.push(("/home/alex/Pictures".into(), "Pictures".into()));
        spec.grants.sound = Some(crate::SoundSockets {
            pipewire: Some("/run/user/1000/pipewire-0".into()),
            pulse: Some("/run/user/1000/pulse/native".into()),
        });
        spec.files.push("/home/alex/Documents/report.odt".into());
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &HostDesktop::default());
        assert_eq!(after(&a, "--bind", "/home/alex/Pictures"), Some("/home/app/Pictures"));
        assert_eq!(after(&a, "--ro-bind", "/run/user/1000/pulse/native"), Some("/run/user/app/pulse/native"));
        assert_eq!(after(&a, "--bind", "/home/alex/Documents/report.odt"), Some("/home/alex/Documents/report.odt"));
        assert!(!a.iter().any(|x| x.contains("/home/alex/Documents/") && !x.ends_with("report.odt")));
    }

    #[test]
    fn read_only_folders_are_bound_read_only() {
        let (_t, mut spec) = fixture(NetworkPolicy::None, true);
        spec.grants.read_only_folders.push(("/home/alex/Music".into(), "Music".into()));
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &HostDesktop::default());
        assert_eq!(after(&a, "--ro-bind", "/home/alex/Music"), Some("/home/app/Music"));
        assert_eq!(after(&a, "--bind", "/home/alex/Music"), None);
    }

    #[test]
    fn an_activation_token_reaches_the_app() {
        let (_t, mut spec) = fixture(NetworkPolicy::None, true);
        spec.env.push(("XDG_ACTIVATION_TOKEN".into(), "token-1".into()));
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &HostDesktop::default());
        assert_eq!(after(&a, "--setenv", "XDG_ACTIVATION_TOKEN"), Some("token-1"));
    }

    #[test]
    fn the_accessibility_proxy_is_the_only_bus() {
        let (_t, mut spec) = fixture(NetworkPolicy::None, true);
        spec.grants.a11y = Some("/run/user/1000/iliada/a11y/x.sock".into());
        spec.grants.homer_line = Some("/run/user/1000/iliada/browsers/x".into());
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &HostDesktop::default());
        assert_eq!(after(&a, "--ro-bind", "/run/user/1000/iliada/a11y/x.sock"), Some("/run/user/app/at-spi/bus"));
        assert_eq!(after(&a, "--ro-bind", "/run/user/1000/iliada/browsers/x"), Some("/run/user/app/homer"));
        assert_eq!(after(&a, "--setenv", "AT_SPI_BUS_ADDRESS"), Some("unix:path=/run/user/app/at-spi/bus"));
        assert!(!a.iter().any(|x| x.contains("/run/user/1000/bus")), "no host D-Bus session bus");
    }

    #[test]
    fn windows_match_the_desktop() {
        let look = Look {
            dark: true,
            buttons: "close,minimize,maximize:".into(),
            mac: true,
            font: "Open Sans".into(),
            mono: "Noto Sans Mono".into(),
        };
        let desktop = HostDesktop { look: Some(look), ..HostDesktop::default() };
        let (_d, spec) = fixture(NetworkPolicy::None, true);
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &desktop);
        let files = Look::dir(&appdir::host_files(&spec.data_dir));
        assert_eq!(after(&a, "--ro-bind-try", &files.join("config").display().to_string()), Some(look::GUEST_CONFIG));
        let defaults = files.join("defaults").display().to_string();
        assert_eq!(after(&a, "--ro-bind-try", &defaults), Some(look::GUEST_DEFAULTS));
        assert_eq!(after(&a, "--setenv", "GSETTINGS_BACKEND"), Some("keyfile"));
        // What those settings are called, for apps that come without it.
        let schemas = desktop.schemas.display().to_string();
        assert_eq!(after(&a, "--ro-bind-try", &schemas), Some("/run/host/share/glib-2.0/schemas"));
        // No window, nothing to match.
        let (_d, spec) = fixture(NetworkPolicy::None, false);
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &desktop);
        assert_eq!(after(&a, "--setenv", "GSETTINGS_BACKEND"), None);
    }

    #[test]
    fn identity_files_describe_only_the_app_user() {
        let t = tempfile::tempdir().unwrap();
        write_identity(t.path()).unwrap();
        let passwd = std::fs::read_to_string(t.path().join(".cache/iliada/passwd")).unwrap();
        assert!(passwd.starts_with("app:x:") && passwd.contains(":/home/app:"), "{passwd}");
        assert_eq!(passwd.lines().count(), 1);
        let id = std::fs::read_to_string(t.path().join(".cache/iliada/machine-id")).unwrap();
        assert!(id.trim().len() == 32 && id.trim().bytes().all(|b| b.is_ascii_hexdigit()), "{id}");
        let (_d, spec) = fixture(NetworkPolicy::None, false);
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &HostDesktop::default());
        assert!(a.iter().any(|x| x == "/etc/machine-id"), "D-Bus ends a program without it");
        assert!(
            a.windows(3)
                .any(|w| w[0] == "--ro-bind-try" && w[1].ends_with(".cache/iliada/passwd") && w[2] == "/etc/passwd")
        );
    }

    #[test]
    fn nat_shares_network() {
        let (_d, spec) = fixture(NetworkPolicy::Nat, false);
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &HostDesktop::default());
        assert!(a.contains(&"--share-net".to_string()));
        assert_eq!(after(&a, "--ro-bind-try", "/etc/resolv.conf"), Some("/etc/resolv.conf"));
        let (_d, spec) = fixture(NetworkPolicy::None, false);
        let a = bwrap_args(&spec, &HostIsolationConfig::example(), &HostDesktop::default());
        assert!(!a.iter().any(|x| x == "/etc/resolv.conf"), "no DNS without network");
    }
}
