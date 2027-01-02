//! The permission prompt: drawn by Iliada, never by the app asking.
//!
//!   iliada-prompt --app GIMP --wants "access your Pictures folder" \
//!                 --purpose "…" [--icon /Applications/GIMP.app/Contents/Resources/gimp.png]
//!
//!   iliada-prompt --app Firefox --notice "Firefox is made for …"
//!
//! Exit status: 0 allowed, 1 not allowed, 2 closed without answering. With
//! `--notice` it only tells the user something (one OK button; exit 0).
//! `iliada-run` runs it before starting an app and remembers the answer.
//!
//! It is an overlay (a layer-shell surface, like COSMIC's own password
//! dialog), not a window: it stays above every app, so it can't end up hidden
//! behind another window, and no app can cover it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use cosmic::app::{Settings, Task};
use cosmic::iced::keyboard::{self, Key, key::Named};
use cosmic::iced::platform_specific::runtime::wayland::layer_surface::{IcedOutput, SctkLayerSurfaceSettings};
use cosmic::iced::platform_specific::shell::commands::layer_surface::{
    Anchor, KeyboardInteractivity, Layer, get_layer_surface,
};
use cosmic::iced::{Alignment, Length, Subscription, event, window};
use cosmic::widget;
use cosmic::{Core, Element, executor};
use iliada_settings::fl;
use iliada_settings::i18n::lookup;

#[derive(Debug, Clone, Default)]
struct Ask {
    app: String,
    wants: String,
    purpose: String,
    /// A name in the icon theme (the app's tile), or a picture's path.
    icon: Option<String>,
    /// A message instead of a question.
    notice: String,
}

/// Untrusted text (it comes from the app's bundle): no control characters,
/// bounded length.
fn clean(s: &str, max: usize) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s,
    }
}

fn parse() -> Option<Ask> {
    let mut a = Ask::default();
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let v = it.next()?;
        match flag.as_str() {
            "--app" => a.app = clean(&v, 60),
            "--wants" => a.wants = clean(&v, 120),
            "--purpose" => a.purpose = clean(&v, 300),
            "--icon" => a.icon = Some(v),
            "--notice" => a.notice = clean(&v, 400),
            _ => return None,
        }
    }
    (!a.app.is_empty() && (!a.wants.is_empty() || !a.notice.is_empty())).then_some(a)
}

const WIDTH: f32 = 480.0;

/// What the app wants, in the user's language. `iliada-run` passes the
/// capability's English words; anything else is shown as it came.
fn wants(english: &str) -> String {
    translate(english).unwrap_or_else(|| english.to_owned())
}

fn translate(english: &str) -> Option<String> {
    let key = match english {
        "use your camera" => "wants-camera",
        "use your microphone" => "wants-microphone",
        "know your approximate location" => "wants-location-coarse",
        "know your precise location" => "wants-location-precise",
        "read your clipboard" => "wants-clipboard-read",
        "write to your clipboard" => "wants-clipboard-write",
        "open a file you choose" => "wants-file",
        "show notifications" => "wants-notifications",
        "record your screen" => "wants-screen",
        "play sound" => "wants-sound",
        "use the internet" => "wants-internet",
        "use your Projects folder and this computer's developer tools" => "wants-developer",
        _ => {
            let folder = english.strip_prefix("access your ")?.strip_suffix(" folder")?;
            let name = lookup(&format!("folder-{}", folder.to_lowercase()))?;
            return Some(fl!("wants-folder", folder = name));
        }
    };
    lookup(key)
}

/// The app's reason, in the user's language when it is one Iliada wrote
/// (the folder reasons in agora's recipes, and the one for apps that gave
/// none); an app's own words are shown as they came.
fn purpose(english: &str) -> String {
    translate_purpose(english).unwrap_or_else(|| english.to_owned())
}

fn translate_purpose(english: &str) -> Option<String> {
    if english == iliada_bundle::INFERRED_PURPOSE {
        return lookup("purpose-inferred");
    }
    // The reasons agora's recipes give, in the user's language.
    let key = match english {
        "To play sound." => Some("purpose-play-sound"),
        "To record sound." => Some("purpose-record-sound"),
        "To make video calls." => Some("purpose-video-calls"),
        iliada_bundle::DEVELOPER_PURPOSE => Some("purpose-developer"),
        _ => None,
    };
    if let Some(key) = key {
        return lookup(key);
    }
    let folder = english.strip_prefix("To open and save files in your ")?.strip_suffix(" folder.")?;
    let name = lookup(&format!("folder-{}", folder.to_lowercase()))?;
    Some(fl!("purpose-folder", folder = name))
}

/// The app's name and its reason, as people see them elsewhere.
fn shown(mut ask: Ask) -> Ask {
    ask.app = iliada_types::lang::app_name(&ask.app).to_owned();
    ask.purpose = purpose(&ask.purpose);
    ask
}

/// The question, as a sentence.
fn title(a: &Ask) -> String {
    fl!("prompt-title", app = a.app.as_str(), wants = wants(&a.wants))
}

/// Tall enough for the question and the app's reason: wrapped lines are
/// estimated from the text (the content also scrolls, so nothing is cut).
fn height(a: &Ask) -> f32 {
    let lines = |text: &str, per_line: usize| text.chars().count().div_ceil(per_line).max(1) as f32;
    if !a.notice.is_empty() {
        return (176.0 + 21.0 * lines(&a.notice, 56)).clamp(190.0, 560.0);
    }
    let title = lines(&title(a), 40);
    let purpose = if a.purpose.is_empty() { 0.0 } else { lines(&a.purpose, 62) };
    (226.0 + 30.0 * title + 20.0 * purpose).clamp(260.0, 640.0)
}

/// What a key does: the exit status, if it closes the window. Enter answers
/// no question: someone may be typing when it opens.
fn key_closes(key: &Key, notice: bool) -> Option<i32> {
    match key {
        Key::Named(Named::Enter | Named::Escape) if notice => Some(0),
        Key::Named(Named::Escape) => Some(2),
        _ => None,
    }
}

/// Returns once `there` says no.
fn wait_while(mut there: impl FnMut() -> bool, look_every: Duration) {
    while there() {
        std::thread::sleep(look_every);
    }
}

fn main() {
    let Some(mut ask) = parse() else {
        eprintln!("usage: iliada-prompt --app NAME (--wants TEXT [--purpose TEXT] | --notice TEXT) [--icon NAME|PATH]");
        std::process::exit(2);
    };
    ask = shown(ask);
    if ask.notice == iliada_bundle::CLOSED_AT_ONCE {
        ask.notice = fl!("app-closed-at-once", app = ask.app.as_str());
    }
    if !ask.wants.is_empty() {
        // Whoever asked waits for the answer. Gone, nobody needs it.
        let asker = std::os::unix::process::parent_id();
        std::thread::spawn(move || {
            wait_while(|| std::os::unix::process::parent_id() == asker, Duration::from_millis(500));
            std::process::exit(2);
        });
    }
    let settings = Settings::default().no_main_window(true).exit_on_close(false);
    let _ = cosmic::app::run::<App>(settings, ask);
    // Closed without an answer.
    std::process::exit(2);
}

#[derive(Debug, Clone)]
enum Message {
    Answer(bool),
    Key(Key),
}

struct App {
    core: Core,
    ask: Ask,
    surface: window::Id,
}

impl cosmic::Application for App {
    type Executor = executor::Default;
    type Flags = Ask;
    type Message = Message;
    const APP_ID: &'static str = "org.iliada.Prompt";

    fn core(&self) -> &Core {
        &self.core
    }
    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, ask: Ask) -> (Self, Task<Message>) {
        let surface = window::Id::unique();
        let size = (WIDTH as u32, height(&ask) as u32);
        let overlay = get_layer_surface(SctkLayerSurfaceSettings {
            id: surface,
            layer: Layer::Overlay,
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
            // No anchor: centred on the screen in use.
            anchor: Anchor::empty(),
            output: IcedOutput::Active,
            namespace: "iliada-prompt".into(),
            size: Some((Some(size.0), Some(size.1))),
            ..Default::default()
        });
        (App { core, ask, surface }, overlay)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Answer(allow) => std::process::exit(if allow { 0 } else { 1 }),
            Message::Key(key) => {
                if let Some(code) = key_closes(&key, !self.ask.notice.is_empty()) {
                    std::process::exit(code);
                }
                Task::none()
            }
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        event::listen_with(|event, status, _| match event {
            // A button that Tab reached keeps its Enter.
            event::Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) if status == event::Status::Ignored => {
                Some(Message::Key(key))
            }
            _ => None,
        })
    }

    fn view(&self) -> Element<'_, Message> {
        // There is no main window; the prompt is the overlay.
        widget::text("").into()
    }

    fn view_window(&self, id: window::Id) -> Element<'_, Message> {
        let content = if id == self.surface { self.prompt() } else { widget::text("").into() };
        widget::container(content)
            .class(cosmic::theme::Container::Dialog(true))
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

impl App {
    fn prompt(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let icon: Element<_> = match &self.ask.icon {
            Some(p) if Path::new(p).is_file() => {
                widget::icon::icon(widget::icon::from_path(PathBuf::from(p))).size(64).into()
            }
            Some(name) if !name.contains('/') => widget::icon::from_name(name.as_str()).size(64).icon().into(),
            _ => widget::icon::from_name("dialog-question").size(64).icon().into(),
        };
        if !self.ask.notice.is_empty() {
            let col = widget::column::with_capacity(3)
                .push(icon)
                .push(widget::text::body(self.ask.notice.as_str()).width(Length::Fill).align_x(Alignment::Center))
                .push(widget::button::suggested(fl!("ok")).on_press(Message::Answer(true)))
                .spacing(spacing.space_s)
                .align_x(Alignment::Center);
            return widget::scrollable(widget::container(col).center_x(Length::Fill).padding(spacing.space_m))
                .height(Length::Fill)
                .into();
        }
        let mut col = widget::column::with_capacity(5)
            .push(icon)
            .push(widget::text::title4(title(&self.ask)).width(Length::Fill).align_x(Alignment::Center))
            .spacing(spacing.space_s)
            .align_x(Alignment::Center);
        if !self.ask.purpose.is_empty() {
            col = col
                .push(widget::text::caption(self.ask.purpose.as_str()).width(Length::Fill).align_x(Alignment::Center));
        }
        col = col.push(widget::text::caption(fl!("prompt-later")).width(Length::Fill).align_x(Alignment::Center));
        let buttons = widget::row::with_capacity(2)
            .push(widget::button::standard(fl!("dont-allow")).on_press(Message::Answer(false)))
            .push(widget::button::suggested(fl!("allow")).on_press(Message::Answer(true)))
            .spacing(spacing.space_s);
        col = col.push(buttons);
        widget::scrollable(widget::container(col).center_x(Length::Fill).padding(spacing.space_m))
            .height(Length::Fill)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iliada_types::{Capability, ClipboardAccess, FileScope, KnownDir, LocationPrecision};

    #[test]
    fn keys_close_a_message_but_never_allow_anything() {
        let (enter, esc) = (Key::Named(Named::Enter), Key::Named(Named::Escape));
        assert_eq!((key_closes(&enter, true), key_closes(&esc, true)), (Some(0), Some(0)));
        assert_eq!((key_closes(&enter, false), key_closes(&esc, false)), (None, Some(2)));
        assert_eq!(key_closes(&Key::Character("y".into()), false), None);
    }

    #[test]
    fn a_short_message_gets_a_short_window() {
        let notice = |n: usize| Ask { app: "A".into(), notice: "x".repeat(n), ..Ask::default() };
        assert!(height(&notice(100)) < 230.0);
        assert!(height(&notice(400)) > 320.0);
    }

    #[test]
    fn the_app_has_the_name_it_has_in_applications() {
        let ask = |app: &str| Ask { app: app.into(), wants: "play sound".into(), ..Ask::default() };
        iliada_types::lang::with(true, || {
            assert_eq!(shown(ask("Archive Manager")).app, "Συμπιεσμένα αρχεία");
            assert_eq!(shown(ask("Firefox")).app, "Firefox");
        });
        iliada_types::lang::with(false, || assert_eq!(shown(ask("Archive Manager")).app, "Archive Manager"));
    }

    #[test]
    fn a_question_ends_when_nobody_waits_for_the_answer() {
        let mut looks = 0;
        wait_while(
            || {
                looks += 1;
                looks < 4
            },
            Duration::ZERO,
        );
        assert_eq!(looks, 4);
    }

    #[test]
    fn every_capability_has_words_in_each_language() {
        let mut caps = vec![
            Capability::Camera,
            Capability::Microphone,
            Capability::Location(LocationPrecision::Coarse),
            Capability::Location(LocationPrecision::Precise),
            Capability::Clipboard(ClipboardAccess::Read),
            Capability::Clipboard(ClipboardAccess::Write),
            Capability::Files(FileScope::UserPicked),
            Capability::Notifications,
            Capability::ScreenCapture,
            Capability::Sound,
            Capability::Developer,
        ];
        for d in [KnownDir::Documents, KnownDir::Downloads, KnownDir::Music, KnownDir::Pictures, KnownDir::Videos] {
            caps.push(Capability::Files(FileScope::KnownDir(d)));
        }
        for cap in caps {
            let english = cap.to_string();
            assert!(translate(&english).is_some(), "no message for {english:?}");
        }
        assert_eq!(wants("juggle"), "juggle");
        for d in [KnownDir::Documents, KnownDir::Downloads, KnownDir::Music, KnownDir::Pictures, KnownDir::Videos] {
            let english = format!("To open and save files in your {} folder.", d.name());
            assert!(translate_purpose(&english).is_some(), "no words for {english:?}");
        }
        assert!(translate_purpose(iliada_bundle::INFERRED_PURPOSE).is_some());
        for english in ["To play sound.", "To record sound.", "To make video calls.", iliada_bundle::DEVELOPER_PURPOSE]
        {
            assert!(translate_purpose(english).is_some(), "no words for {english:?}");
        }
        assert_eq!(purpose("To show your maps."), "To show your maps.");
    }
}
