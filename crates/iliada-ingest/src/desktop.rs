//! Minimal freedesktop `.desktop` entry parsing and icon lookup.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct DesktopEntry {
    pub file: PathBuf,
    pub name: Option<String>,
    /// Basename of the program in `Exec=`, field codes stripped.
    pub exec: Option<String>,
    /// The program itself when `Exec=` says where it is
    /// (`/usr/share/code/code`), relative to the app's tree.
    pub program: Option<PathBuf>,
    pub icon: Option<String>,
    pub categories: Vec<String>,
    pub mime_types: Vec<String>,
    pub no_display: bool,
}

/// Find the most relevant desktop entry under `<root>/usr/share/applications`,
/// or else the one in the app's own folder.
pub fn find(root: &Path, package: &str) -> Option<DesktopEntry> {
    among_applications(root, package).or_else(|| in_own_folder(root, package))
}

/// Spotify's package has its launcher in `usr/share/spotify/spotify.desktop`,
/// and a script, which a translation never runs, puts it in its place.
fn in_own_folder(root: &Path, package: &str) -> Option<DesktopEntry> {
    let app = package.split('-').next().filter(|a| !a.is_empty())?;
    let file = root.join("usr/share").join(app).join(format!("{app}.desktop"));
    parse(&file).filter(|d| d.exec.is_some() && !d.no_display)
}

fn among_applications(root: &Path, package: &str) -> Option<DesktopEntry> {
    let dir = root.join("usr/share/applications");
    let (mut entries, hidden): (Vec<DesktopEntry>, Vec<DesktopEntry>) = fs::read_dir(&dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "desktop"))
        .filter_map(|e| parse(&e.path()))
        .partition(|d| !d.no_display);
    entries.sort_by_key(|d| {
        let stem = d.file.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        (!stem.contains(package), d.file.clone())
    });
    let mut entry = entries.into_iter().next()?;
    // The links an app opens can be in a hidden launcher of their own
    // (`vscode:`, which is how a sign-in page leads back to VS Code).
    for link in hidden.into_iter().filter(|h| h.exec == entry.exec).flat_map(|h| h.mime_types) {
        if link.starts_with("x-scheme-handler/") && !entry.mime_types.contains(&link) {
            entry.mime_types.push(link);
        }
    }
    Some(entry)
}

pub fn parse(path: &Path) -> Option<DesktopEntry> {
    let text = fs::read_to_string(path).ok()?;
    let mut d = DesktopEntry { file: path.to_owned(), ..Default::default() };
    let mut in_main = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "Name" => d.name = Some(v.to_owned()),
            "Exec" => {
                let program = v
                    .split_whitespace()
                    .find(|t| !t.starts_with('%') && *t != "env" && !t.contains('='))
                    .map(|t| t.trim_matches('"'));
                d.exec = program.map(|t| t.rsplit('/').next().unwrap_or(t).to_owned());
                d.program = program.and_then(|t| t.strip_prefix('/')).map(PathBuf::from);
            }
            "Icon" => d.icon = Some(v.to_owned()),
            "Categories" => d.categories = split_list(v),
            "MimeType" => d.mime_types = split_list(v),
            "NoDisplay" => d.no_display = v.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    Some(d)
}

fn split_list(v: &str) -> Vec<String> {
    v.split(';').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

/// An app whose launcher says it works over the internet: a browser, mail,
/// chat, or one that opens web links. Its sandbox gets the network.
pub fn internet_app(d: &DesktopEntry) -> bool {
    const KINDS: [&str; 7] =
        ["Network", "WebBrowser", "Email", "Chat", "InstantMessaging", "IRCClient", "FileTransfer"];
    d.categories.iter().any(|c| KINDS.contains(&c.as_str()))
        || d.mime_types.iter().any(|m| m == "x-scheme-handler/http" || m == "x-scheme-handler/https")
}

/// Resolve an `Icon=` value to a file inside the extracted tree, preferring
/// large PNGs, then SVG, then pixmaps. Absolute values are re-rooted.
pub fn find_icon(root: &Path, icon: &str) -> Option<PathBuf> {
    if icon.starts_with('/') {
        let p = root.join(icon.trim_start_matches('/'));
        return p.is_file().then_some(p);
    }
    let sizes = ["512x512", "256x256", "128x128", "96x96", "64x64", "48x48", "scalable"];
    for size in sizes {
        for ext in ["png", "svg"] {
            let p = root.join(format!("usr/share/icons/hicolor/{size}/apps/{icon}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    ["png", "svg", "xpm"]
        .iter()
        .map(|ext| root.join(format!("usr/share/pixmaps/{icon}.{ext}")))
        .find(|p| p.is_file())
        .or_else(|| opt_icon(root, icon))
        .or_else(|| own_folder_icon(root, icon))
}

/// Spotify keeps its icons in a folder of its own, under names of their own:
/// `usr/share/spotify/icons/spotify-linux-512.png` for "spotify-client".
fn own_folder_icon(root: &Path, icon: &str) -> Option<PathBuf> {
    let app = icon.split('-').next().filter(|a| !a.is_empty())?;
    let mut found = Vec::new();
    collect_files(&root.join("usr/share").join(app).join("icons"), 2, &mut found);
    ["512.png", "256.png", "128.png"].iter().find_map(|size| {
        let is_it = |p: &&PathBuf| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(app) && n.ends_with(size))
        };
        found.iter().find(is_it).cloned()
    })
}

/// Vendor packages (Google Chrome, Brave, Edge…) keep their icon under /opt
/// and install it from a script, which a translation never runs.
fn opt_icon(root: &Path, icon: &str) -> Option<PathBuf> {
    let wanted = [
        format!("{icon}.png"),
        format!("{icon}.svg"),
        "product_logo_256.png".into(),
        "product_logo_128.png".into(),
        "product_logo_64.png".into(),
        "product_logo_48.png".into(),
    ];
    let mut found = Vec::new();
    collect_files(&root.join("opt"), 4, &mut found);
    wanted.iter().find_map(|w| found.iter().find(|p| p.file_name().is_some_and(|n| n == w.as_str())).cloned())
}

fn collect_files(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() && depth > 0 => collect_files(&p, depth - 1, out),
            Ok(t) if t.is_file() => out.push(p),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browsers_and_mail_get_the_internet() {
        let entry = |categories: &[&str], mime: &[&str]| DesktopEntry {
            file: PathBuf::new(),
            name: None,
            exec: None,
            program: None,
            icon: None,
            categories: categories.iter().map(|s| s.to_string()).collect(),
            mime_types: mime.iter().map(|s| s.to_string()).collect(),
            no_display: false,
        };
        // Google Chrome's launcher.
        assert!(internet_app(&entry(&["Network", "WebBrowser"], &["text/html", "x-scheme-handler/https"])));
        assert!(internet_app(&entry(&["Office", "Email"], &[])));
        // A calculator stays offline.
        assert!(!internet_app(&entry(&["GNOME", "Utility", "Calculator"], &[])));
    }

    #[test]
    fn links_of_a_hidden_launcher_count_for_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let apps = dir.path().join("usr/share/applications");
        fs::create_dir_all(&apps).unwrap();
        let write = |name: &str, text: &str| fs::write(apps.join(name), format!("[Desktop Entry]\n{text}")).unwrap();
        write("a.code.desktop", "Name=Code\nExec=/usr/share/code/code %F\nMimeType=text/plain;\n");
        write(
            "a.code.links.desktop",
            "Name=Links\nNoDisplay=true\nExec=/usr/share/code/code --open-url %U\nMimeType=x-scheme-handler/vscode;text/x-no;\n",
        );
        write("other.desktop", "Name=Other\nNoDisplay=true\nExec=other\nMimeType=x-scheme-handler/other;\n");
        let d = find(dir.path(), "code").unwrap();
        assert_eq!(d.name.as_deref(), Some("Code"));
        assert_eq!(d.mime_types, ["text/plain", "x-scheme-handler/vscode"]);
    }

    #[test]
    fn finds_a_launcher_in_the_apps_own_folder() {
        // Spotify's.
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("usr/share/spotify");
        fs::create_dir_all(&own).unwrap();
        let text =
            "[Desktop Entry]\nName=Spotify\nIcon=spotify-client\nExec=spotify %U\nMimeType=x-scheme-handler/spotify;\n";
        fs::write(own.join("spotify.desktop"), text).unwrap();
        let d = find(dir.path(), "spotify-client").unwrap();
        assert_eq!(d.icon.as_deref(), Some("spotify-client"));
        assert_eq!(d.exec.as_deref(), Some("spotify"));
        assert_eq!(d.mime_types, ["x-scheme-handler/spotify"]);
        // One in the usual folder comes first.
        let apps = dir.path().join("usr/share/applications");
        fs::create_dir_all(&apps).unwrap();
        assert!(find(dir.path(), "spotify-client").is_some(), "the usual folder is empty");
        fs::write(apps.join("a.desktop"), "[Desktop Entry]\nName=Usual\nExec=spotify\n").unwrap();
        assert_eq!(find(dir.path(), "spotify-client").unwrap().name.as_deref(), Some("Usual"));
    }

    #[test]
    fn parses_exec_and_lists() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.desktop");
        fs::write(
            &p,
            "[Desktop Entry]\nName=Gimp\nExec=env FOO=1 /usr/bin/gimp-2.10 %U\nIcon=gimp\nCategories=Graphics;2DGraphics;\nMimeType=image/png;\n[Desktop Action new]\nName=Other\n",
        )
        .unwrap();
        let d = parse(&p).unwrap();
        assert_eq!(d.name.as_deref(), Some("Gimp"));
        assert_eq!(d.exec.as_deref(), Some("gimp-2.10"));
        assert_eq!(d.program.as_deref(), Some(Path::new("usr/bin/gimp-2.10")));
        assert_eq!(d.categories, ["Graphics", "2DGraphics"]);
        assert_eq!(d.mime_types, ["image/png"]);
    }

    #[test]
    fn finds_a_vendor_icon_under_opt() {
        // Google Chrome: Icon=google-chrome, the logo only in /opt.
        let root = tempfile::tempdir().unwrap();
        let chrome = root.path().join("opt/google/chrome");
        fs::create_dir_all(&chrome).unwrap();
        for size in [48, 256] {
            fs::write(chrome.join(format!("product_logo_{size}.png")), "png").unwrap();
        }
        assert_eq!(find_icon(root.path(), "google-chrome"), Some(chrome.join("product_logo_256.png")));
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(find_icon(empty.path(), "google-chrome"), None);
        // Spotify's.
        let own = empty.path().join("usr/share/spotify/icons");
        fs::create_dir_all(&own).unwrap();
        for file in ["spotify-linux-16.png", "spotify-linux-256.png", "spotify-linux-512.png", "spotify_icon.ico"] {
            fs::write(own.join(file), "x").unwrap();
        }
        assert_eq!(find_icon(empty.path(), "spotify-client"), Some(own.join("spotify-linux-512.png")));
        assert_eq!(find_icon(empty.path(), "other"), None);
    }
}
