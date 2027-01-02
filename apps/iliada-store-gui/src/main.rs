//! agora, Iliada's app marketplace.
//!
//! A COSMIC app over the `iliada-store` engine: browse the signed catalog,
//! install, update and open apps. Installing is exactly dragging the `.app`
//! into Applications, after the download is verified against the catalog.

mod i18n;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use cosmic::app::{CosmicFlags, Settings, Task};
use cosmic::dbus_activation::{self, Details};
use cosmic::iced::platform_specific::shell::commands::activation;
use cosmic::iced::{self, Alignment, Length, Size, Subscription, event, keyboard};
use cosmic::widget::segmented_button::Selectable;
use cosmic::widget::{self, nav_bar};
use cosmic::{ApplicationExt, Core, Element, executor};
use futures_util::{Stream, StreamExt};
use iliada_bundle::policy::{AppFacts, Policy};
use iliada_catalog::{AppEntry, Catalog, words};
use iliada_settings::Progress;
use iliada_settings::app_icon::{AppIcon, keep_tiles};
use iliada_store::translate::{self, DebianApp};
use iliada_store::{Installed, Store, StoreConfig};
use iliada_system::protocol::{Request, Status as SystemStatus};
use iliada_system::software::{CATALOG as SOFTWARE, Item, Kind};
use iliada_types::lang::app_name;
use iliada_types::text::plain;

/// Room on the right of a scrolled list, so its scrollbar covers no text.
const SCROLLBAR_ROOM: u16 = 16;

const CATEGORIES: [&str; 7] = ["Internet", "Office", "Graphics", "Media", "Development", "Utilities", "Games"];

/// The search box, to put the person in it.
static SEARCH_BOX: std::sync::LazyLock<widget::Id> = std::sync::LazyLock::new(widget::Id::unique);

/// What a key does to the search when no other part of the window needs it.
#[derive(Debug, Clone, PartialEq)]
enum SearchKey {
    /// Typing anywhere searches, as in Settings.
    Start(String),
    /// Esc in the search box.
    Clear,
}

fn search_key(key: &keyboard::Key, held: keyboard::Modifiers, status: event::Status) -> Option<SearchKey> {
    match (key, status) {
        (keyboard::Key::Character(c), event::Status::Ignored)
            if !held.control() && !held.alt() && !held.logo() && !c.trim().is_empty() =>
        {
            Some(SearchKey::Start(if held.shift() { c.to_uppercase() } else { c.to_string() }))
        }
        // The box keeps Esc for itself; without a box, on_escape hears of it.
        (keyboard::Key::Named(keyboard::key::Named::Escape), event::Status::Captured) => Some(SearchKey::Clear),
        _ => None,
    }
}

/// A category's icon in the sidebar, like the other pages there.
fn category_icon(category: &str) -> &'static str {
    match category {
        "Internet" => "web-browser-symbolic",
        "Office" => "x-office-document-symbolic",
        "Graphics" => "applications-graphics-symbolic",
        "Media" => "applications-multimedia-symbolic",
        "Development" => "applications-engineering-symbolic",
        "Games" => "applications-games-symbolic",
        _ => "applications-utilities-symbolic",
    }
}

/// What an app could reach before it is installed, from the capabilities its
/// recipe declares (ADR 0007): the same generated words as Settings → Privacy.
/// Apps whose catalog entry lists none share one note above the list.
fn capabilities(app: &AppEntry) -> Option<String> {
    let asks = app.permissions.as_ref()?;
    let r = Policy::preview(&AppFacts::from_catalog(&app.id, &app.name, app.network, asks.iter().map(String::as_str)));
    Some(fl!("app-reach", uses = r.summary.join(", "), worst = r.worst_case))
}

/// What a Search extension will see, in plain words (ADR 0009). Only a
/// keyword Iliada would accept is shown.
fn search_extension(app: &AppEntry) -> Option<String> {
    let s = app.search.as_ref().filter(|s| iliada_bundle::search::check_keyword(&s.keyword).is_ok())?;
    let keyword = s.keyword.as_str();
    Some(if app.network {
        fl!("search-extension-card-internet", keyword = keyword)
    } else {
        fl!("search-extension-card", keyword = keyword)
    })
}

fn main() -> cosmic::iced::Result {
    let settings = Settings::default().size(Size::new(960.0, 720.0));
    // `--search <words>` opens agora with that search (Homer's "show in
    // agora" intent, links from elsewhere).
    let args: Vec<String> = std::env::args().collect();
    let search = args.iter().position(|a| a == "--search").and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
    // One agora: started again, the open one comes forward (with that search).
    let asked = Some(search.as_str()).filter(|s| !s.is_empty());
    let Some(_only) = iliada_settings::one_window::claim(<App as cosmic::Application>::APP_ID, asked) else {
        return Ok(());
    };
    cosmic::app::run_single_instance::<App>(settings, Flags { search })
}

#[derive(Debug, Clone, Default)]
struct Flags {
    search: String,
}

impl CosmicFlags for Flags {
    /// What to search for.
    type SubCommand = String;
    type Args = Vec<String>;
    fn action(&self) -> Option<&String> {
        Some(&self.search).filter(|s| !s.trim().is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Page {
    Discover,
    Category(&'static str),
    /// Command-line software and background services: part of the system,
    /// not apps.
    System(Kind),
    Installed,
}

#[derive(Debug, Clone)]
enum Status {
    Idle,
    Working(String),
    Failed(String),
    /// The app is installed but didn't start.
    OpenFailed(String),
    /// The app couldn't be moved to the Trash.
    TrashFailed(String),
}

// Messages are moved around once each; boxing the large one buys nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
enum Message {
    Loaded(Result<Catalog, String>),
    Icon(String, Option<Vec<u8>>, bool),
    Search(String),
    SearchKey(SearchKey),
    /// Show or hide what an app could reach.
    Details(String),
    Install(String),
    Done(String, Result<(), String>),
    Open(String),
    /// Its window is there (or it is not coming).
    Opened(String, Result<(), String>),
    /// Move an installed app to the Trash, as Files does.
    Trash(String),
    Refresh,
    /// Apps came or went, here or elsewhere (Welcome, Files, Homer).
    LookAgain,
    System(Result<SystemStatus, String>),
    Change(String, Request),
    Changed(String, Progress),
    /// Build an app that isn't in agora from Debian's package.
    Build(String),
    Built(String, Result<(), String>),
    /// Get an app from its maker's download (Google Chrome), by its URL.
    FromMaker(&'static str),
}

struct App {
    core: Core,
    nav: nav_bar::Model,
    /// The page on the left they are on, also while a search covers it.
    chosen: nav_bar::Id,
    store: Arc<Store>,
    catalog: Option<Result<Catalog, String>>,
    installed: BTreeMap<String, Installed>,
    apps_dir: PathBuf,
    icons: BTreeMap<String, AppIcon>,
    status: BTreeMap<String, Status>,
    /// Apps on their way to opening.
    opening: std::collections::HashSet<String>,
    search: String,
    /// The app whose details are showing.
    details: Option<String>,
    system: Option<Result<SystemStatus, String>>,
    /// Desktop apps Debian has (search offers to build those not in agora).
    debian: Vec<DebianApp>,
    /// Makers' apps being set up, also when it was not asked for here.
    on_the_way: Vec<&'static str>,
    /// The app last moved to the Trash, said at the top of Installed.
    trashed: Option<String>,
}

/// Says when something is added to, removed from or renamed in a folder
/// (and once at the start). Quiet otherwise, so agora is not redrawn.
fn watch(dir: &Path) -> impl Stream<Item = Message> + use<> {
    let seen: Option<[Option<SystemTime>; 2]> = None;
    futures_util::stream::unfold((dir.to_owned(), seen), |(dir, seen)| async move {
        loop {
            let changed = async |p: &Path| tokio::fs::metadata(p).await.and_then(|m| m.modified()).ok();
            let now = [changed(&dir).await, changed(&translate::status_file()).await];
            if seen != Some(now) {
                return Some((Message::LookAgain, (dir, Some(now))));
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    })
}

/// A search looks everywhere, so no page on the left is marked while its
/// results show. Without it, the page they were on is marked again.
fn mark_page(nav: &mut nav_bar::Model, page: nav_bar::Id, search: &str) {
    if search.trim().is_empty() {
        nav.activate(page);
    } else {
        // The model's own `deactivate()` leaves it as it is.
        Selectable::deactivate(nav, page);
    }
}

impl App {
    fn page(&self) -> Page {
        self.nav.data::<Page>(self.chosen).cloned().unwrap_or(Page::Discover)
    }

    /// What is searched for now, or nothing.
    fn search_for(&mut self, text: String) {
        self.search = text;
        mark_page(&mut self.nav, self.chosen, &self.search);
    }

    fn load_catalog(&self) -> Task<Message> {
        let store = self.store.clone();
        cosmic::task::future(async move { Message::Loaded(store.catalog().await.map_err(|e| format!("{e:#}"))) })
    }

    fn row<'a>(&'a self, app: &'a AppEntry) -> Element<'a, Message> {
        let spacing = cosmic::theme::spacing();
        let icon: Element<_> = match self.icons.get(&app.id) {
            Some(h) => widget::icon::icon(h.handle()).size(56).into(),
            None if icon_on_its_way(app, self.installed.contains_key(&app.id)) => icon_placeholder(),
            None => picture(self.installed.get(&app.id), "package-x-generic"),
        };
        let size = format!("{:.0}", app.local_archive().map_or(0, |a| a.size) as f64 / 1e6);
        let mut meta = fl!("size-mb", size = size);
        if app.network {
            meta.push_str("  ·  ");
            meta.push_str(&fl!("uses-internet"));
        }
        let mut text = widget::column::with_capacity(6)
            .push(widget::text::title4(app_name(&app.name)))
            .push(widget::text::body(app.summary.as_str()))
            .push(widget::text::caption(meta));
        if let Some(line) = search_extension(app) {
            text = text.push(widget::text::caption(line));
        }
        if let Some(line) = capabilities(app) {
            if self.details.as_ref() == Some(&app.id) {
                text = text.push(widget::text::caption(line));
            }
            let label = if self.details.as_ref() == Some(&app.id) { fl!("details-hide") } else { fl!("details") };
            text = text.push(widget::button::link(label).padding(0).on_press(Message::Details(app.id.clone())));
        }
        let text = text.spacing(spacing.space_xxxs).width(Length::Fill);

        let installed = self.installed.get(&app.id);
        let action: Element<_> = match self.status.get(&app.id) {
            Some(Status::Working(what)) => widget::row::with_capacity(2)
                .push(widget::progress_bar::circular::Circular::new().size(20.0))
                .push(widget::text::body(what.as_str()))
                .spacing(spacing.space_xs)
                .align_y(Alignment::Center)
                .into(),
            _ => match installed {
                Some(i) if i.version != app.version => {
                    widget::button::suggested(fl!("update")).on_press(Message::Install(app.id.clone())).into()
                }
                Some(_) => self.open_buttons(&app.id),
                None => widget::button::suggested(fl!("get")).on_press(Message::Install(app.id.clone())).into(),
            },
        };
        let mut col = widget::column::with_capacity(2).push(
            widget::row::with_capacity(3)
                .push(icon)
                .push(text)
                .push(action)
                .spacing(spacing.space_m)
                .align_y(Alignment::Center),
        );
        if let Some(Status::Failed(e)) = self.status.get(&app.id) {
            col = col.push(widget::text::caption(fl!("install-failed", error = e.as_str())));
        }
        if let Some(Status::OpenFailed(e)) = self.status.get(&app.id) {
            col = col.push(widget::text::caption(fl!("open-failed", error = e.as_str())));
        }
        if let Some(Status::TrashFailed(e)) = self.status.get(&app.id) {
            col = col.push(widget::text::caption(fl!("trash-failed", error = e.as_str())));
        }
        widget::container(col.spacing(spacing.space_xxs))
            .padding(spacing.space_s)
            .class(cosmic::theme::Container::Card)
            .width(Length::Fill)
            .into()
    }
}

/// How long agora says "Opening…" at most.
const OPENING: Duration = Duration::from_secs(15);

async fn windows() -> usize {
    let out = tokio::process::Command::new("lswt").arg("-j").output().await;
    out.map_or(0, |o| iliada_types::toplevel::parse_lswt(&String::from_utf8_lossy(&o.stdout)).len())
}

/// An app that agora has no copy of, built on this computer.
async fn build(from: translate::BuiltFrom<'_>) -> Result<(), String> {
    let r = async {
        let cfg = StoreConfig::from_env()?;
        let list = cfg.app_list.unwrap_or_else(|| "/etc/iliada/apps.toml".into());
        translate::install(&cfg.apps_dir, &list, from, Duration::from_secs(30 * 60), &|_| {}).await
    };
    r.await.map_err(|e| format!("{e:#}"))
}

/// Starts an app and waits until its window is there, it ends, or it takes
/// too long.
async fn open_app(path: &std::path::Path) -> Result<(), String> {
    let before = windows().await;
    let mut child = tokio::process::Command::new("iliada-run").arg(path).spawn().map_err(|e| e.to_string())?;
    let start = std::time::Instant::now();
    loop {
        let ended = child.try_wait().ok().flatten().is_some();
        if opened(before, windows().await, ended, start.elapsed()) {
            // Whenever it ends, it is not left behind as a dead process.
            tokio::spawn(async move { child.wait().await });
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// Whether an app that was started is open, or no longer on its way. If it
/// could not start, `iliada-run` says so in a window of its own.
fn opened(before: usize, now: usize, ended: bool, after: Duration) -> bool {
    now > before || ended || after >= OPENING
}

fn load_system() -> Task<Message> {
    cosmic::task::future(async { Message::System(iliada_system::client::status().await.map_err(|e| format!("{e:#}"))) })
}

/// What most people look for first, in this order: the top of Discover.
const POPULAR: &[&str] = &[
    "org.debian.firefox-esr",
    "org.debian.libreoffice-writer",
    "org.debian.libreoffice-calc",
    "org.debian.vlc-bin",
    "org.debian.thunderbird",
    "org.debian.gimp",
    "org.debian.rhythmbox",
    "org.debian.shotcut",
];

/// An app's place among [`POPULAR`], after all of them if it is not there.
fn popularity(id: &str) -> usize {
    POPULAR.iter().position(|p| *p == id).unwrap_or(POPULAR.len())
}

/// Apps from their makers that most people look for. The others would push
/// Firefox and VLC out of sight.
const POPULAR_MAKERS: &[&str] = &["Google Chrome", "Spotify", "Discord", "Telegram", "Viber"];

/// Whether an app's row waits for its icon. An installed app has one here, and
/// one the catalog has no icon for gets a plain one rather than an empty tile.
fn icon_on_its_way(app: &AppEntry, installed: bool) -> bool {
    app.icon.is_some() && !installed
}

/// A calm empty tile where an app's icon goes while it loads (not a generic
/// icon, which reads as something else, like a settings gear).
fn icon_placeholder<'a>() -> Element<'a, Message> {
    widget::container(widget::Space::new())
        .width(Length::Fixed(56.0))
        .height(Length::Fixed(56.0))
        .class(cosmic::theme::Container::Card)
        .into()
}

/// Where agora keeps the app icons it downloaded, so they show at once the
/// next time (`~/.cache/iliada/agora-icons`).
fn icon_cache() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("iliada/agora-icons"))
}

/// An app's icon in the cache: `<id>.svg` or `<id>.png`.
fn cached_icon(dir: &Path, id: &str, svg: bool) -> PathBuf {
    dir.join(format!("{id}.{}", if svg { "svg" } else { "png" }))
}

/// An app's icon as the dock shows it once it is on this computer; until
/// then, the one of the icon theme called `name`.
fn picture<'a>(installed: Option<&Installed>, name: &'static str) -> Element<'a, Message> {
    let export = Path::new(iliada_bundle::DESKTOP_EXPORT);
    let icon = installed
        .and_then(|i| iliada_bundle::Bundle::open(&i.path).ok())
        .and_then(|bundle| iliada_bundle::desktop_icon(&bundle, export));
    match icon {
        Some(path) if path.starts_with('/') => {
            widget::icon::icon(widget::icon::from_path(PathBuf::from(path))).size(56).into()
        }
        Some(tile) => widget::icon::from_name(tile).size(56).icon().into(),
        None => widget::icon::from_name(name).size(56).icon().into(),
    }
}

/// A version as its maker writes it, without Debian's "1:" in front.
fn plain_version(version: &str) -> &str {
    match version.split_once(':') {
        Some((epoch, rest)) if epoch.bytes().all(|b| b.is_ascii_digit()) => rest,
        _ => version,
    }
}

impl App {
    /// An app from its maker's own download (Google Chrome): Get builds it
    /// on this computer, then Open.
    fn maker_row<'a>(&'a self, m: &'static translate::FromMaker) -> Element<'a, Message> {
        let spacing = cosmic::theme::spacing();
        let installed = self.installed.values().find(|i| i.name == m.name);
        // Iliada has an icon for each of these, before and after.
        let icon = picture(None, m.icon);
        let installed = installed.map(|i| i.id.clone());
        let here = installed.is_some();
        let open_failed = installed.as_ref().and_then(|id| self.status.get(id));
        let working = match self.status.get(m.url) {
            Some(Status::Working(what)) => Some(what.clone()),
            _ if installed.is_none() && self.on_the_way.contains(&m.url) => Some(fl!("installing")),
            _ => None,
        };
        let action: Element<_> = match (working, installed) {
            (Some(what), _) => widget::row::with_capacity(2)
                .push(widget::progress_bar::circular::Circular::new().size(20.0))
                .push(widget::text::body(what))
                .spacing(spacing.space_xs)
                .align_y(Alignment::Center)
                .into(),
            (_, Some(id)) => self.open_buttons(&id),
            _ => widget::button::suggested(fl!("get")).on_press(Message::FromMaker(m.url)).into(),
        };
        let mut text = widget::column::with_capacity(4).push(widget::text::title4(m.name)).push(widget::text::body(
            match m.kind {
                translate::Kind::Browser => fl!("browse-the-web"),
                translate::Kind::Developer => fl!("write-code"),
                translate::Kind::Music => fl!("play-music"),
                translate::Kind::Chat => fl!("send-messages"),
                translate::Kind::Mail => fl!("read-mail"),
                translate::Kind::Passwords => fl!("keep-passwords"),
            },
        ));
        // What to know before getting it. Once it is here it only took room
        // from its name, next to Move to Trash.
        if !here {
            text = text
                .push(widget::text::caption(format!(
                    "{}  ·  {}",
                    fl!("maker-size", download = m.download, room = format!("{:.1}", f64::from(m.room) / 1000.0)),
                    fl!("uses-internet")
                )))
                .push(widget::text::caption(fl!("from-maker")));
        }
        let text = text.spacing(spacing.space_xxxs).width(Length::Fill);
        let mut col = widget::column::with_capacity(2).push(
            widget::row::with_capacity(3)
                .push(icon)
                .push(text)
                .push(action)
                .spacing(spacing.space_m)
                .align_y(Alignment::Center),
        );
        if let Some(Status::Failed(e)) = self.status.get(m.url) {
            col = col.push(widget::text::caption(fl!("install-it-failed", error = e.as_str())));
        }
        if let Some(Status::OpenFailed(e)) = open_failed {
            col = col.push(widget::text::caption(fl!("open-failed", error = e.as_str())));
        }
        if let Some(Status::TrashFailed(e)) = open_failed {
            col = col.push(widget::text::caption(fl!("trash-failed", error = e.as_str())));
        }
        widget::container(col.spacing(spacing.space_xxs))
            .padding(spacing.space_s)
            .class(cosmic::theme::Container::Card)
            .width(Length::Fill)
            .into()
    }

    /// Open; while the app is on its way it says so, and a second click
    /// does not start it twice.
    fn open_button(&self, id: &str) -> Element<'_, Message> {
        if self.opening.contains(id) {
            return widget::button::standard(fl!("opening")).into();
        }
        widget::button::standard(fl!("open")).on_press(Message::Open(id.to_owned())).into()
    }

    /// Open, and on the Installed page also Move to Trash.
    fn open_buttons(&self, id: &str) -> Element<'_, Message> {
        let open = self.open_button(id);
        if self.page() != Page::Installed || !self.search.trim().is_empty() {
            return open;
        }
        widget::row::with_capacity(2)
            .push(widget::button::text(fl!("move-to-trash")).on_press(Message::Trash(id.to_owned())))
            .push(open)
            .spacing(cosmic::theme::spacing().space_xs)
            .align_y(Alignment::Center)
            .into()
    }

    /// An installed app agora doesn't list (built from Debian's package, or
    /// dragged in): on the Installed page, so it can be opened or removed.
    fn installed_row<'a>(&'a self, app: &'a Installed) -> Element<'a, Message> {
        let spacing = cosmic::theme::spacing();
        let icon = picture(Some(app), "application-x-executable");
        let text = widget::column::with_capacity(2)
            .push(widget::text::title4(app_name(&app.name)))
            .push(widget::text::caption(fl!("version", version = plain_version(&app.version))))
            .spacing(spacing.space_xxxs)
            .width(Length::Fill);
        let mut col = widget::column::with_capacity(2).push(
            widget::row::with_capacity(3)
                .push(icon)
                .push(text)
                .push(self.open_buttons(&app.id))
                .spacing(spacing.space_m)
                .align_y(Alignment::Center),
        );
        match self.status.get(&app.id) {
            Some(Status::OpenFailed(e)) => {
                col = col.push(widget::text::caption(fl!("open-failed", error = e.as_str())))
            }
            Some(Status::TrashFailed(e)) => {
                col = col.push(widget::text::caption(fl!("trash-failed", error = e.as_str())))
            }
            _ => {}
        }
        widget::container(col.spacing(spacing.space_xxs))
            .padding(spacing.space_s)
            .class(cosmic::theme::Container::Card)
            .width(Length::Fill)
            .into()
    }

    /// An app Debian has that isn't in agora: Build, then Open.
    fn debian_row<'a>(&'a self, d: &'a DebianApp) -> Element<'a, Message> {
        let spacing = cosmic::theme::spacing();
        let suffix = format!(".{}", d.package);
        let installed =
            self.installed.values().find(|i| i.id.ends_with(&suffix) || i.name.eq_ignore_ascii_case(&d.name));
        let icon = picture(installed, "package-x-generic");
        let installed = installed.map(|i| i.id.clone());
        let open_failed = installed.as_ref().and_then(|id| self.status.get(id));
        let action: Element<_> = match (self.status.get(&d.package), installed) {
            (Some(Status::Working(what)), _) => widget::row::with_capacity(2)
                .push(widget::progress_bar::circular::Circular::new().size(20.0))
                .push(widget::text::body(what.as_str()))
                .spacing(spacing.space_xs)
                .align_y(Alignment::Center)
                .into(),
            (_, Some(id)) => self.open_button(&id),
            _ => widget::button::standard(fl!("build")).on_press(Message::Build(d.package.clone())).into(),
        };
        let text = widget::column::with_capacity(3)
            .push(widget::text::title4(d.name.as_str()))
            .push(widget::text::body(d.summary.as_str()))
            .push(widget::text::caption(fl!("from-debian", package = d.package.as_str())))
            .spacing(spacing.space_xxxs)
            .width(Length::Fill);
        let mut col = widget::column::with_capacity(2).push(
            widget::row::with_capacity(3)
                .push(icon)
                .push(text)
                .push(action)
                .spacing(spacing.space_m)
                .align_y(Alignment::Center),
        );
        if let Some(Status::Failed(e)) = self.status.get(&d.package) {
            col = col.push(widget::text::caption(fl!("build-failed", error = e.as_str())));
        }
        if let Some(Status::OpenFailed(e)) = open_failed {
            col = col.push(widget::text::caption(fl!("open-failed", error = e.as_str())));
        }
        widget::container(col.spacing(spacing.space_xxs))
            .padding(spacing.space_s)
            .class(cosmic::theme::Container::Card)
            .width(Length::Fill)
            .into()
    }

    /// What the search box finds anywhere in agora: apps, then software
    /// and services.
    fn search_results(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let needle = plain(self.search.trim());
        let mut list = widget::column::with_capacity(8).spacing(spacing.space_s);
        let mut found = false;
        if let Some(Ok(catalog)) = &self.catalog {
            for app in catalog.apps.iter().filter(|a| {
                [a.name.as_str(), app_name(&a.name), &a.summary, &a.category].iter().any(|f| plain(f).contains(&needle))
                    || words::called(&a.id, &needle)
            }) {
                list = list.push(self.row(app));
                found = true;
            }
        }
        for m in translate::makers().filter(|m| {
            plain(m.name).contains(&needle)
                || m.names.iter().any(|n| plain(n).contains(&needle))
                || translate::is_looked_for(m, &needle)
                || (m.kind == translate::Kind::Browser && words::called("google-chrome", &needle))
        }) {
            list = list.push(self.maker_row(m));
            found = true;
        }
        if let Some(Ok(s)) = &self.system {
            for item in iliada_system::software::search(&needle) {
                list = list.push(self.system_row(item, s));
                found = true;
            }
        }
        // Not in agora yet: Debian has it, and Iliada can build it.
        let in_store = |d: &DebianApp| matches!(&self.catalog, Some(Ok(c)) if translate::in_agora(&c.apps, d));
        let more: Vec<_> =
            translate::search(&self.debian, &needle).into_iter().filter(|d| !in_store(d)).take(20).collect();
        if !more.is_empty() {
            list = list
                .push(widget::text::title4(fl!("not-in-agora")))
                .push(widget::text::caption(fl!("not-in-agora-body")));
            for d in more {
                list = list.push(self.debian_row(d));
                found = true;
            }
        }
        if !found {
            return widget::container(widget::text::body(fl!("nothing-matches", search = self.search.trim())))
                .center(Length::Fill)
                .into();
        }
        widget::scrollable(list.padding([0, SCROLLBAR_ROOM, 0, 0])).height(Length::Fill).into()
    }

    fn system_page(&self, kind: Kind) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let intro = match kind {
            Kind::Software => fl!("software-intro"),
            Kind::Service => fl!("services-intro"),
        };
        let s = match &self.system {
            None => return widget::container(widget::text::body(fl!("loading"))).center(Length::Fill).into(),
            Some(Err(e)) => return widget::container(widget::text::body(e.as_str())).center(Length::Fill).into(),
            Some(Ok(s)) => s,
        };
        let needle = plain(&self.search);
        let mut list = widget::column::with_capacity(SOFTWARE.len() + 2).spacing(spacing.space_s);
        list = list.push(widget::text::body(intro));
        if !s.admin {
            list = list.push(widget::text::caption(fl!("admin-only")));
        }
        for item in SOFTWARE.iter().filter(|i| i.kind == kind).filter(|i| {
            needle.is_empty()
                || plain(i.name).contains(&needle)
                || plain(&i18n::name(i)).contains(&needle)
                || plain(i.summary).contains(&needle)
        }) {
            list = list.push(self.system_row(item, s));
        }
        widget::scrollable(list.padding([0, SCROLLBAR_ROOM, 0, 0])).height(Length::Fill).into()
    }

    fn system_row<'a>(&'a self, item: &'a Item, s: &SystemStatus) -> Element<'a, Message> {
        let spacing = cosmic::theme::spacing();
        let (badge, icon) = match item.kind {
            Kind::Software => (fl!("badge-software"), "utilities-terminal"),
            Kind::Service => (fl!("badge-service"), "network-server"),
        };
        let on = match item.kind {
            Kind::Software => s.tools.iter().any(|t| t == item.id),
            Kind::Service => s.services.iter().any(|x| x.name == item.id && x.on),
        };
        let free = s.admin && s.busy.is_none() && !self.status.values().any(|st| matches!(st, Status::Working(_)));
        let id = item.id.to_owned();
        let (label, request, suggested) = match (item.kind, on) {
            (Kind::Software, false) => (fl!("get"), Request::AddTools { packages: vec![id.clone()] }, true),
            (Kind::Software, true) => (fl!("remove"), Request::RemoveTools { packages: vec![id.clone()] }, false),
            (Kind::Service, false) => (fl!("turn-on"), Request::SetService { name: id.clone(), on: true }, true),
            (Kind::Service, true) => (fl!("turn-off"), Request::SetService { name: id.clone(), on: false }, false),
        };
        let msg = free.then(|| Message::Change(id.clone(), request));
        let action: Element<_> = match self.status.get(item.id) {
            Some(Status::Working(what)) => widget::row::with_capacity(2)
                .push(widget::progress_bar::circular::Circular::new().size(20.0))
                .push(widget::text::body(what.as_str()))
                .spacing(spacing.space_xs)
                .align_y(Alignment::Center)
                .into(),
            _ if suggested => widget::button::suggested(label).on_press_maybe(msg).into(),
            _ => widget::button::standard(label).on_press_maybe(msg).into(),
        };
        let text = widget::column::with_capacity(3)
            .push(widget::text::title4(i18n::name(item)))
            .push(widget::text::body(i18n::summary(item)))
            .push(widget::text::caption(format!("{badge} · {}", i18n::category(item.category))))
            .spacing(spacing.space_xxxs)
            .width(Length::Fill);
        let mut col = widget::column::with_capacity(2).push(
            widget::row::with_capacity(3)
                .push(widget::icon::from_name(icon).size(48).icon())
                .push(text)
                .push(action)
                .spacing(spacing.space_m)
                .align_y(Alignment::Center),
        );
        if let Some(Status::Failed(e)) = self.status.get(item.id) {
            col = col.push(widget::text::caption(fl!("change-failed", error = e.as_str())));
        }
        widget::container(col.spacing(spacing.space_xxs))
            .padding(spacing.space_s)
            .class(cosmic::theme::Container::Card)
            .width(Length::Fill)
            .into()
    }
}

impl cosmic::Application for App {
    type Executor = executor::Default;
    type Flags = Flags;
    type Message = Message;
    const APP_ID: &'static str = "org.iliada.Agora";

    fn core(&self) -> &Core {
        &self.core
    }
    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, Flags { search }: Flags) -> (Self, Task<Message>) {
        let mut nav = nav_bar::Model::default();
        nav.insert()
            .text(fl!("discover"))
            .icon(widget::icon::from_name("starred-symbolic"))
            .data(Page::Discover)
            .activate();
        // Apps for coding come from their makers, who have none for some computers.
        let coding = translate::makers().any(|m| m.kind == translate::Kind::Developer);
        for c in CATEGORIES.into_iter().filter(|c| coding || *c != "Development") {
            nav.insert()
                .text(i18n::category(c))
                .icon(widget::icon::from_name(category_icon(c)))
                .data(Page::Category(c));
        }
        nav.insert()
            .text(fl!("software"))
            .icon(widget::icon::from_name("utilities-terminal-symbolic"))
            .data(Page::System(Kind::Software));
        nav.insert()
            .text(fl!("services"))
            .icon(widget::icon::from_name("network-server-symbolic"))
            .data(Page::System(Kind::Service));
        nav.insert()
            .text(fl!("installed"))
            .icon(widget::icon::from_name("folder-download-symbolic"))
            .data(Page::Installed);

        let cfg = StoreConfig::from_env().expect("built-in catalog key");
        let apps_dir = cfg.apps_dir.clone();
        let store = Arc::new(Store::new(cfg).expect("store"));
        let mut app = App {
            core,
            chosen: nav.active(),
            nav,
            installed: store.installed(),
            apps_dir,
            debian: translate::debian_apps(),
            on_the_way: translate::makers_on_the_way(),
            store,
            catalog: None,
            icons: BTreeMap::new(),
            status: BTreeMap::new(),
            opening: Default::default(),
            search,
            details: None,
            system: None,
            trashed: None,
        };
        mark_page(&mut app.nav, app.chosen, &app.search);
        app.set_header_title(fl!("agora"));
        let title = match app.core.main_window_id() {
            Some(id) => app.set_window_title(fl!("agora"), id),
            None => Task::none(),
        };
        let load = app.load_catalog();
        (app, Task::batch([title, load, load_system()]))
    }

    fn nav_model(&self) -> Option<&nav_bar::Model> {
        Some(&self.nav)
    }

    /// Started again: come forward, with the search it was started for.
    fn dbus_activation(&mut self, msg: dbus_activation::Message) -> Task<Message> {
        if let Details::ActivateAction { action, .. } = msg.msg {
            self.search_for(action);
        }
        match (self.core.main_window_id(), msg.activation_token) {
            (Some(id), Some(token)) => activation::activate(id, token),
            (Some(id), None) => cosmic::iced::window::gain_focus(id),
            (None, _) => Task::none(),
        }
    }

    /// An app installed somewhere else shows as installed here too.
    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            Subscription::run_with(self.apps_dir.clone(), |dir| watch(dir)),
            event::listen_with(|event, status, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                    search_key(&key, modifiers, status).map(Message::SearchKey)
                }
                _ => None,
            }),
        ])
    }

    /// ⌘F or Ctrl+F.
    fn on_search(&mut self) -> Task<Message> {
        widget::text_input::focus(SEARCH_BOX.clone())
    }

    fn on_escape(&mut self) -> Task<Message> {
        self.search_for(String::new());
        Task::none()
    }

    fn on_nav_select(&mut self, id: nav_bar::Id) -> Task<Message> {
        self.chosen = id;
        // The page that was chosen, not the results that covered it.
        self.search_for(String::new());
        if matches!(self.page(), Page::System(_)) {
            return load_system();
        }
        Task::none()
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Loaded(result) => {
                let mut tasks = Vec::new();
                if let Ok(catalog) = &result {
                    let cache = icon_cache();
                    for app in &catalog.apps {
                        let Some(url) = app.icon.clone() else { continue };
                        let (id, svg) = (app.id.clone(), url.ends_with(".svg"));
                        let file = cache.as_deref().map(|dir| cached_icon(dir, &id, svg));
                        // The icon from last time, at once (if it is not shown yet).
                        if !self.icons.contains_key(&id)
                            && let Some(bytes) = file.as_deref().and_then(|f| std::fs::read(f).ok())
                        {
                            self.icons.insert(id.clone(), AppIcon::new(bytes, svg));
                        }
                        // Then the current one, kept for next time.
                        tasks.push(cosmic::task::future(async move {
                            let bytes =
                                async { reqwest::get(&url).await.ok()?.bytes().await.ok().map(|b| b.to_vec()) }.await;
                            if let (Some(bytes), Some(file)) = (&bytes, &file)
                                && std::fs::read(file).ok().as_deref() != Some(bytes.as_slice())
                            {
                                let _ = file.parent().map(std::fs::create_dir_all);
                                let tmp = file.with_extension("part");
                                if std::fs::write(&tmp, bytes).is_ok() {
                                    let _ = std::fs::rename(&tmp, file);
                                }
                            }
                            if let (Some(bytes), Some(file)) = (&bytes, &file) {
                                keep_tiles(file, bytes, svg);
                            }
                            Message::Icon(id, bytes, svg)
                        }));
                    }
                }
                self.catalog = Some(result);
                return Task::batch(tasks);
            }
            Message::Icon(id, Some(bytes), svg) => {
                self.icons.insert(id, AppIcon::new(bytes, svg));
            }
            Message::Icon(_, None, _) => {}
            Message::Search(s) => self.search_for(s),
            Message::SearchKey(SearchKey::Clear) => self.search_for(String::new()),
            Message::SearchKey(SearchKey::Start(letters)) => {
                self.search_for(format!("{}{letters}", self.search));
                return widget::text_input::focus(SEARCH_BOX.clone());
            }
            Message::Details(id) => self.details = if self.details.as_ref() == Some(&id) { None } else { Some(id) },
            Message::Install(id) => {
                let Some(Ok(catalog)) = &self.catalog else { return Task::none() };
                let Some(app) = catalog.apps.iter().find(|a| a.id == id).cloned() else { return Task::none() };
                self.trashed = None;
                let what = if self.installed.contains_key(&id) { fl!("updating") } else { fl!("installing") };
                self.status.insert(id.clone(), Status::Working(what));
                let store = self.store.clone();
                return cosmic::task::future(async move {
                    let r = store.install(&app, &|_, _| {}).await.map(|_| ()).map_err(|e| format!("{e:#}"));
                    Message::Done(id, r)
                });
            }
            Message::Done(id, r) => {
                match r {
                    Ok(()) => {
                        self.status.insert(id, Status::Idle);
                    }
                    Err(e) => {
                        self.status.insert(id, Status::Failed(e));
                    }
                }
                self.installed = self.store.installed();
            }
            Message::FromMaker(url) => {
                self.status.insert(url.to_owned(), Status::Working(fl!("downloading-setting-up")));
                return cosmic::task::future(async move {
                    let r = build(translate::BuiltFrom::Url(url)).await;
                    Message::Built(url.to_owned(), r)
                });
            }
            Message::Build(package) => {
                self.status.insert(package.clone(), Status::Working(fl!("building")));
                return cosmic::task::future(async move {
                    let r = build(translate::BuiltFrom::Debian(&package)).await;
                    Message::Built(package, r)
                });
            }
            Message::Built(package, r) => {
                self.status.insert(
                    package,
                    match r {
                        Ok(()) => Status::Idle,
                        Err(e) => Status::Failed(e),
                    },
                );
                self.installed = self.store.installed();
            }
            Message::Open(id) => {
                if let Some(app) = self.installed.get(&id)
                    && self.opening.insert(id.clone())
                {
                    self.status.remove(&id);
                    let path = app.path.clone();
                    return cosmic::task::future(async move { Message::Opened(id, open_app(&path).await) });
                }
            }
            Message::Opened(id, r) => {
                self.opening.remove(&id);
                // Say so on the app's card, instead of nothing happening.
                if let Err(e) = r {
                    self.status.insert(id, Status::OpenFailed(e));
                }
            }
            Message::Trash(id) => match self.store.trash(&id) {
                Ok(name) => {
                    self.status.remove(&id);
                    self.trashed = Some(name);
                    self.installed = self.store.installed();
                }
                Err(e) => {
                    self.status.insert(id, Status::TrashFailed(format!("{e:#}")));
                }
            },
            Message::LookAgain => {
                self.installed = self.store.installed();
                self.on_the_way = translate::makers_on_the_way();
            }
            Message::Refresh => {
                self.installed = self.store.installed();
                self.debian = translate::debian_apps();
                return Task::batch([self.load_catalog(), load_system()]);
            }
            Message::System(s) => self.system = Some(s),
            Message::Change(id, request) => {
                let what = match &request {
                    Request::AddTools { .. } => fl!("installing"),
                    Request::RemoveTools { .. } => fl!("removing"),
                    Request::SetService { on: true, .. } => fl!("turning-on"),
                    _ => fl!("turning-off"),
                };
                self.status.insert(id.clone(), Status::Working(what));
                return cosmic::task::stream(
                    iliada_settings::run(request).map(move |p| Message::Changed(id.clone(), p)),
                );
            }
            Message::Changed(id, Progress::Finished(r)) => {
                match r {
                    Ok(_) => self.status.insert(id, Status::Idle),
                    Err(e) => self.status.insert(id, Status::Failed(e)),
                };
                return load_system();
            }
            Message::Changed(_, Progress::Event(_)) => {}
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let page = self.page();
        // The clear button only once there is something to clear.
        let mut search = widget::text_input::search_input(fl!("search"), &self.search)
            .id(SEARCH_BOX.clone())
            .on_input(Message::Search)
            .width(Length::Fill);
        if !self.search.is_empty() {
            search = search.on_clear(Message::Search(String::new()));
        }
        let header = widget::row::with_capacity(2)
            .push(search)
            .push(widget::button::icon(widget::icon::from_name("view-refresh-symbolic")).on_press(Message::Refresh))
            .spacing(spacing.space_s)
            .align_y(Alignment::Center);

        if !self.search.trim().is_empty() {
            return widget::column::with_capacity(2)
                .push(header)
                .push(self.search_results())
                .spacing(spacing.space_m)
                .padding(spacing.space_m)
                .into();
        }
        if let Page::System(kind) = &page {
            return widget::column::with_capacity(2)
                .push(header)
                .push(self.system_page(*kind))
                .spacing(spacing.space_m)
                .padding(spacing.space_m)
                .into();
        }
        let body: Element<_> = match &self.catalog {
            None => widget::container(widget::text::body(fl!("loading-catalog"))).center(Length::Fill).into(),
            Some(Err(e)) => widget::container(
                widget::column::with_capacity(2)
                    .push(widget::text::title4(fl!("agora-unavailable")))
                    .push(widget::text::body(e.as_str()))
                    .spacing(spacing.space_s)
                    .align_x(Alignment::Center),
            )
            .center(Length::Fill)
            .into(),
            Some(Ok(catalog)) => {
                let needle = plain(&self.search);
                let mut apps: Vec<&AppEntry> = catalog
                    .apps
                    .iter()
                    .filter(|a| match &page {
                        Page::Discover => true,
                        Page::Category(c) => a.category == *c,
                        Page::Installed => self.installed.contains_key(&a.id),
                        Page::System(_) => false,
                    })
                    .filter(|a| {
                        needle.is_empty()
                            || plain(&a.name).contains(&needle)
                            || plain(app_name(&a.name)).contains(&needle)
                            || plain(&a.summary).contains(&needle)
                    })
                    .collect();
                let discover = page == Page::Discover;
                if discover {
                    apps.sort_by_key(|a| popularity(&a.id));
                }
                // Apps from their makers (Google Chrome): with the browsers.
                let from_makers: Vec<_> = translate::makers()
                    .filter(|m| match &page {
                        Page::Discover => true,
                        Page::Category(c) => {
                            *c == match m.kind {
                                translate::Kind::Browser | translate::Kind::Chat | translate::Kind::Mail => "Internet",
                                translate::Kind::Passwords => "Utilities",
                                translate::Kind::Developer => "Development",
                                translate::Kind::Music => "Media",
                            }
                        }
                        Page::Installed => self.installed.values().any(|i| i.name == m.name),
                        Page::System(_) => false,
                    })
                    .filter(|m| needle.is_empty() || plain(m.name).contains(&needle))
                    .collect();
                // On Installed, also the apps agora doesn't list.
                let others: Vec<&Installed> = match &page {
                    Page::Installed => self
                        .installed
                        .values()
                        .filter(|i| !catalog.apps.iter().any(|a| a.id == i.id))
                        .filter(|i| !translate::makers().any(|m| m.name == i.name))
                        .filter(|i| {
                            needle.is_empty()
                                || plain(&i.name).contains(&needle)
                                || plain(app_name(&i.name)).contains(&needle)
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                let trashed = self.trashed.as_ref().filter(|_| page == Page::Installed);
                if apps.is_empty() && from_makers.is_empty() && others.is_empty() && trashed.is_none() {
                    widget::container(widget::text::body(fl!("no-apps-here"))).center(Length::Fill).into()
                } else {
                    let mut list =
                        widget::column::with_capacity(apps.len() + others.len() + 3).spacing(spacing.space_s);
                    if apps.iter().any(|a| a.permissions.is_none()) {
                        list = list.push(widget::text::caption(fl!("apps-ask-first")));
                    }
                    if discover {
                        list = list.push(widget::text::title4(fl!("popular")));
                    }
                    let (first, mut later): (Vec<_>, Vec<_>) =
                        from_makers.into_iter().partition(|m| !discover || POPULAR_MAKERS.contains(&m.name));
                    for m in first {
                        list = list.push(self.maker_row(m));
                    }
                    let mut more = false;
                    for app in apps {
                        if discover && !more && popularity(&app.id) == POPULAR.len() {
                            more = true;
                            list = list.push(widget::text::title4(fl!("more-apps")));
                            for m in later.drain(..) {
                                list = list.push(self.maker_row(m));
                            }
                        }
                        list = list.push(self.row(app));
                    }
                    // Without agora's own list there was no such heading.
                    for m in later {
                        list = list.push(self.maker_row(m));
                    }
                    for app in others {
                        list = list.push(self.installed_row(app));
                    }
                    let list = widget::scrollable(list.padding([0, SCROLLBAR_ROOM, 0, 0])).height(Length::Fill);
                    // Above the list, not in it: seen however far down the
                    // removed app was.
                    let said =
                        trashed.map(|name| widget::text::body(fl!("moved-to-trash", name = app_name(name))).into());
                    widget::column::with_children(said.into_iter().chain([list.into()]).collect::<Vec<_>>())
                        .spacing(spacing.space_s)
                        .into()
                }
            }
        };
        widget::column::with_capacity(2)
            .push(header)
            .push(body)
            .spacing(spacing.space_m)
            .padding(spacing.space_m)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popular_apps_from_makers_exist() {
        for name in POPULAR_MAKERS {
            assert!(translate::FROM_MAKER.iter().any(|m| m.name == *name), "{name}");
        }
    }

    #[test]
    fn no_app_is_left_without_an_icon() {
        let app = |icon: Option<&str>| AppEntry {
            id: "org.x.player".into(),
            name: "Player".into(),
            summary: String::new(),
            category: "Media".into(),
            version: "1".into(),
            network: false,
            archive: None,
            archives: Default::default(),
            icon: icon.map(Into::into),
            permissions: None,
            search: None,
        };
        assert!(icon_on_its_way(&app(Some("https://x/icon.png")), false));
        assert!(!icon_on_its_way(&app(Some("https://x/icon.png")), true), "its own is on this computer");
        assert!(!icon_on_its_way(&app(None), false), "none will come");
        assert!(!icon_on_its_way(&app(None), true));
    }

    #[test]
    fn versions_are_shown_as_their_makers_write_them() {
        assert_eq!(plain_version("1:1.3.4.258"), "1.3.4.258");
        assert_eq!(plain_version("8.39.3"), "8.39.3");
        assert_eq!(plain_version("v:2"), "v:2");
    }

    #[test]
    fn opening_ends_with_a_window_or_a_reason() {
        let soon = Duration::from_secs(1);
        assert!(!opened(2, 2, false, soon), "still on its way");
        assert!(opened(2, 3, false, soon));
        assert!(opened(2, 2, true, soon), "it was open already, or could not start");
        assert!(opened(2, 2, false, OPENING), "not for ever");
    }

    #[test]
    fn no_page_is_marked_while_a_search_shows() {
        let mut nav = nav_bar::Model::default();
        nav.insert().data(Page::Discover).activate();
        let games = nav.insert().data(Page::Installed).id();
        nav.activate(games);
        mark_page(&mut nav, games, "chess");
        assert!(nav.active_data::<Page>().is_none());
        mark_page(&mut nav, games, " ");
        assert_eq!(nav.active(), games);
    }

    #[test]
    fn typing_anywhere_searches_and_esc_clears() {
        use event::Status::{Captured, Ignored};
        use keyboard::{Key, Modifiers, key::Named};
        let c = Key::Character("c".into());
        let none = Modifiers::empty();
        assert_eq!(search_key(&c, none, Ignored), Some(SearchKey::Start("c".into())));
        assert_eq!(search_key(&c, Modifiers::SHIFT, Ignored), Some(SearchKey::Start("C".into())));
        // In the search box already: it types there by itself.
        assert_eq!(search_key(&c, none, Captured), None);
        // Shortcuts are not words.
        for held in [Modifiers::CTRL, Modifiers::ALT, Modifiers::LOGO] {
            assert_eq!(search_key(&c, held, Ignored), None);
        }
        assert_eq!(search_key(&Key::Character(" ".into()), none, Ignored), None);
        assert_eq!(search_key(&Key::Named(Named::Escape), none, Captured), Some(SearchKey::Clear));
        assert_eq!(search_key(&Key::Named(Named::Enter), none, Ignored), None);
    }
}
