//! Homer, the assistant: ask it to do things ("install Firefox and turn on SSH").
//!
//! Two faces of one program:
//! * **The app** (`iliada-assistant-app`, "Homer" in Applications): a
//!   window with your conversations in the sidebar (each one saved, and
//!   continued where you left it) and **Activity**: everything the assistant
//!   did, with Undo where an action can be reversed, and every change made
//!   to this computer from anywhere.
//! * **The quick panel** (`--panel`, Alt+Space anywhere): a large "Ask
//!   Iliada…" field and the answer below it; Esc closes. Its conversations
//!   are saved too, and "Open in Homer" continues one in the app.
//!   `--ask <question>` asks at once (the search's "Ask Homer" row, Super+O).
//!
//! The sidebar keeps the history in sections: **Chats** (from the app, the
//! panel and search), **Terminal** (Homer mode, by folder) and **Tasks**
//! (quick one-shot requests, kept for a day, folded away), with a search
//! field above. History can be turned off in Settings → Homer.
//!
//! In Ask mode each action appears as a card with Allow / Don't Allow; in
//! Auto mode actions run and are listed as they happen.
//!
//! One Homer is open at a time. Starting him again brings the open one
//! forward: the app takes what the panel would have been asked, as a new
//! conversation, and a panel hands its conversation to the app and closes
//! (or comes forward itself while he is in the middle of something, or
//! when history is off and only the panel has the conversation).

use std::path::PathBuf;
use std::sync::Arc;

use cosmic::app::{Settings, Task};
use cosmic::iced::keyboard::{Key, key::Named};
use cosmic::iced::widget::scrollable::{RelativeOffset, snap_to};
use cosmic::iced::{Alignment, Length, Size, Subscription};
use cosmic::widget::{self, nav_bar, settings};
use cosmic::{ApplicationExt, Core, Element, executor};
use iliada_assistant::history::{
    Conversation, ConversationStore, Line, LineKind, Source, Summary, sections, short_path,
};
use iliada_assistant::{Activity, Assistant};
use iliada_system::client;
use iliada_system::protocol::{AssistantMode, AssistantSettings, Provider, model_name};
use serde_json::Value;
use tokio::sync::{Mutex, mpsc, oneshot};

/// Things people commonly ask, shown before the first question. Not what is
/// so already: he offered dark mode when it was dark.
fn suggestions(dark: bool, firefox: bool) -> Vec<String> {
    let mut out = vec![if dark {
        iliada_settings::fl!("homer-suggest-light")
    } else {
        iliada_settings::fl!("homer-suggest-dark")
    }];
    if !firefox {
        out.push(iliada_settings::fl!("homer-suggest-firefox"));
    }
    out.push(iliada_settings::fl!("homer-suggest-volume"));
    out.push(iliada_settings::fl!("homer-suggest-disk"));
    out.push(iliada_settings::fl!("homer-suggest-week"));
    out
}

/// Esc while typing in a box: the box keeps the key, so `on_escape` never
/// hears of it.
fn box_took_esc(key: &Key, status: cosmic::iced::event::Status) -> bool {
    status == cosmic::iced::event::Status::Captured && matches!(key, Key::Named(Named::Escape))
}

#[derive(Debug, Clone, Default)]
struct Flags {
    panel: bool,
    open: Option<String>,
    /// Ask this at once (from the search).
    ask: Option<String>,
    /// `--from search`: the panel was opened from search.
    search: bool,
}

fn parse_flags() -> Flags {
    let mut f = Flags::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--panel" => f.panel = true,
            "--open" => f.open = args.next(),
            "--ask" => f.ask = args.next().map(|q| q.replace(['\n', '\r'], " ")),
            "--from" => f.search = args.next().as_deref() == Some("search"),
            _ => {}
        }
    }
    f
}

/// A request line that asks a question (the rest of the line) rather than
/// opening a conversation.
const ASK: &str = "ask\t";
/// A request line to the panel: the app is starting and takes over. The
/// panel answers with one line: [`BUSY`], or the conversation it had open
/// (empty: none) just before it closes.
const TAKE_OVER: &str = "app\t";
const BUSY: &str = "busy\t";

/// The running window listens here; a later start asks it to come forward
/// (and to open a conversation).
fn socket_path(panel: bool) -> Option<PathBuf> {
    let name = if panel { "iliada-assistant.sock" } else { "iliada-assistant-app.sock" };
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(name))
}

/// The socket this window listens on, claimed before the window opens so a
/// quick second start can't open a second one.
static LISTENER: std::sync::OnceLock<std::os::unix::net::UnixListener> = std::sync::OnceLock::new();

/// What a later start sends: the request, then the activation token it was
/// started with (empty: none), which lets the open window come to the front.
fn request_lines(request: &str) -> String {
    let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
    format!("{request}\n{}\n", token.replace(['\n', '\r'], ""))
}

/// The request for a window that is already open: ask, or open a conversation.
fn show_request(flags: &Flags) -> String {
    match &flags.ask {
        Some(q) => format!("{ASK}{q}"),
        None => flags.open.clone().unwrap_or_default(),
    }
}

/// Sends `request` to the window listening at `path`; `None` when none is.
fn send(path: &std::path::Path, request: &str) -> Option<std::os::unix::net::UnixStream> {
    use std::io::Write;
    let mut s = std::os::unix::net::UnixStream::connect(path).ok()?;
    s.write_all(request_lines(request).as_bytes()).ok()?;
    Some(s)
}

/// `false`: one of this kind is open already (and was asked to come forward).
fn claim_instance(flags: &Flags) -> bool {
    let Some(path) = socket_path(flags.panel) else { return true };
    for _ in 0..2 {
        match std::os::unix::net::UnixListener::bind(&path) {
            Ok(l) => {
                let _ = l.set_nonblocking(true);
                let _ = LISTENER.set(l);
                return true;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                if send(&path, &show_request(flags)).is_some() {
                    return false;
                }
                // Left over from one that was stopped: take it over.
                let _ = std::fs::remove_file(&path);
            }
            Err(_) => return true,
        }
    }
    true
}

/// What the panel said when the app asked to take over.
#[derive(Debug, PartialEq)]
enum TakeOver {
    /// No panel is open any more; its conversation, if it had one.
    Free(Option<String>),
    /// The panel stays, and came forward: he is in the middle of something,
    /// or its conversation is saved nowhere.
    Busy,
}

fn take_over(panel: &std::path::Path) -> TakeOver {
    use std::io::BufRead;
    let Some(s) = send(panel, TAKE_OVER) else { return TakeOver::Free(None) };
    // A panel that does not answer never keeps the app from opening.
    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(3)));
    let mut line = String::new();
    let _ = std::io::BufReader::new(s).read_line(&mut line);
    if line.starts_with(BUSY) {
        return TakeOver::Busy;
    }
    TakeOver::Free(Some(line.trim().to_owned()).filter(|l| !l.is_empty()))
}

/// Makes this the one Homer. `false`: another is open and came forward.
fn only_one(flags: &mut Flags) -> bool {
    if flags.panel {
        if socket_path(false).is_some_and(|app| send(&app, &show_request(flags)).is_some()) {
            return false;
        }
        return claim_instance(flags);
    }
    if !claim_instance(flags) {
        return false;
    }
    match socket_path(true).map(|panel| take_over(&panel)) {
        Some(TakeOver::Busy) => {
            if let Some(p) = socket_path(false) {
                let _ = std::fs::remove_file(p);
            }
            false
        }
        Some(TakeOver::Free(conversation)) => {
            // Asked for one of its own, it opens that.
            if flags.open.is_none() && flags.ask.is_none() {
                flags.open = conversation;
            }
            true
        }
        None => true,
    }
}

/// The quick panel's size (Alt+Space).
const PANEL_WIDTH: f32 = 760.0;
const PANEL_HEIGHT: f32 = 560.0;

fn main() -> cosmic::iced::Result {
    let mut flags = parse_flags();
    if !only_one(&mut flags) {
        return Ok(());
    }
    let size = if flags.panel { Size::new(PANEL_WIDTH, PANEL_HEIGHT) } else { Size::new(1040.0, 720.0) };
    cosmic::app::run::<App>(Settings::default().size(size), flags)
}

/// The approval the assistant is waiting for.
type Pending = Arc<std::sync::Mutex<Option<oneshot::Sender<bool>>>>;

/// The later start waiting for an answer.
type Caller = Arc<std::os::unix::net::UnixStream>;

/// What a sidebar entry opens.
#[derive(Debug, Clone, PartialEq)]
enum Nav {
    New,
    Activity,
    Conversation(String),
    /// A section's name (Chats, a Terminal folder): opens nothing.
    Heading,
    /// Tasks: shows or hides them.
    Tasks,
}

#[derive(Debug, Clone, PartialEq)]
enum Page {
    Chat,
    Activity,
}

#[derive(Debug, Clone)]
enum Message {
    Ready(Result<AssistantSettings, String>),
    /// The person came back to this window, or Homer is not set up yet:
    /// Settings may have changed.
    Look,
    /// This window has the keyboard.
    Front,
    Looked(Result<AssistantSettings, String>),
    Input(String),
    Send,
    Suggest(String),
    Note(String),
    /// A piece of the answer as it is written.
    Piece(String),
    /// The model stopped writing (it may act, then write again).
    PieceEnd,
    Approve(String, Pending),
    Answer(bool),
    /// The answer, what this session has cost, and the conversation so far.
    Reply(Result<String, String>, f64, Vec<Value>),
    /// A plain request asked while he was busy: its line and answer, or
    /// `None` when the model should take it.
    Errand(String, Option<(String, Result<String, String>)>),
    OpenSettings,
    /// Settings opens with this activation token, so it comes to the front
    /// even when it is already open behind this window.
    OpenSettingsWith(Option<String>),
    NewConversation,
    Open(String),
    DeleteConversation,
    OpenInApp,
    ShowActivity,
    Loaded(Vec<Activity>, Result<Vec<iliada_system::Change>, String>),
    Undo(usize),
    /// The undo's outcome, and the conversation the action came from.
    Undone(Result<String, String>, Option<String>),
    Dismiss,
    /// Typed in the sidebar's search field.
    Search(String),
    /// Esc: all the conversations again, and back to writing.
    EndSearch,
    /// Show or hide the Tasks section.
    ToggleTasks,
    /// "Clear history…": asks first.
    ClearAll,
    ClearAllConfirmed,
    CancelClear,
    /// Esc (the panel).
    Close,
    /// Started again: come forward (and open this conversation), with the
    /// activation token of that start.
    Show(Option<String>, Option<String>),
    /// Started again with a question: come forward and ask it.
    AskNow(String, Option<String>),
    /// The app is starting (the panel): hand over and close, or say busy.
    HandOver(Caller, Option<String>),
}

/// Something asked while Homer was busy.
struct Waiting {
    text: String,
    /// A plain request, being done right now.
    at_once: bool,
}

/// Where lines about something done meanwhile go: at the end, but above the
/// answer being written and above "Install Firefox…", whose "✓" looks for it
/// in the last line.
fn meanwhile_at(lines: &[Line], answer: Option<usize>) -> usize {
    match (answer, lines.last()) {
        (Some(i), _) => i.min(lines.len()),
        (None, Some(l)) if l.kind == LineKind::Note && l.text.ends_with('…') => lines.len() - 1,
        _ => lines.len(),
    }
}

struct App {
    core: Core,
    panel: bool,
    settings: Option<Result<AssistantSettings, String>>,
    assistant: Option<Arc<Mutex<Assistant>>>,
    /// Whether he can hold a conversation (there is an API key).
    converses: bool,
    /// Does plain requests while he is busy with something else.
    errands: Option<iliada_assistant::Errands>,
    /// Asked while he was busy.
    waiting: Vec<Waiting>,
    conversation: Conversation,
    /// The keys' times when he connected (`keys_changed`).
    keys: [Option<std::time::SystemTime>; 2],
    /// What the conversation cost before this session.
    spent_before: f64,
    input: String,
    busy: bool,
    approval: Option<(String, Pending)>,
    /// The answer being written right now (its line).
    writing: Option<usize>,
    /// The line the latest answer was written into.
    written: Option<usize>,
    page: Page,
    nav: nav_bar::Model,
    conversations: Vec<Summary>,
    /// What the sidebar is filtered by.
    query: String,
    show_tasks: bool,
    /// "Delete all conversations?" is showing.
    confirm_clear: bool,
    /// New conversations start here (the panel: Panel or Search).
    source: Source,
    activity: Vec<Activity>,
    changes: Option<Result<Vec<iliada_system::Change>, String>>,
    undoing: Option<usize>,
    notice: Option<String>,
    scroll: widget::Id,
    field: widget::Id,
    search: widget::Id,
    /// The window has had the keyboard before.
    was_front: bool,
    /// Asked from the search before the assistant was ready.
    pending: Option<String>,
}

/// Bridges the assistant's callbacks to the window.
struct Window {
    tx: mpsc::UnboundedSender<Message>,
}

#[async_trait::async_trait]
impl iliada_assistant::Frontend for Window {
    async fn approve(&self, action: &str) -> bool {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Message::Approve(action.to_owned(), Arc::new(std::sync::Mutex::new(Some(tx)))));
        rx.await.unwrap_or(false)
    }
    fn progress(&self, text: &str) {
        let _ = self.tx.send(Message::Note(text.to_owned()));
    }
    fn text(&self, piece: &str) {
        let _ = self.tx.send(Message::Piece(piece.to_owned()));
    }
    fn text_end(&self) {
        let _ = self.tx.send(Message::PieceEnd);
    }
}

async fn read_settings() -> Result<AssistantSettings, String> {
    client::status().await.map(|s| s.assistant).map_err(|e| format!("{e:#}"))
}

/// When the person's keys were last changed. Homer reads his key as he
/// connects, so a key corrected in Settings means connecting again.
fn keys_changed() -> [Option<std::time::SystemTime>; 2] {
    [Provider::Anthropic, Provider::OpenRouter]
        .map(|p| std::fs::metadata(iliada_assistant::api::key_path(p)?).ok()?.modified().ok())
}

/// Accepts "come forward" requests from later starts (with a conversation
/// to open, or an empty line).
fn show_requests() -> impl futures_util::Stream<Item = Message> {
    use tokio::io::AsyncBufReadExt;
    futures_util::stream::unfold(None::<tokio::net::UnixListener>, |listener| async move {
        let listener = match listener {
            Some(l) => l,
            None => match LISTENER.get().and_then(|l| l.try_clone().ok()).map(tokio::net::UnixListener::from_std) {
                Some(Ok(l)) => l,
                // No socket: never yield (a second start opens a second window).
                _ => std::future::pending().await,
            },
        };
        let mut message = Message::Show(None, None);
        if let Ok((stream, _)) = listener.accept().await {
            let (mut line, mut token) = (String::new(), String::new());
            let mut reader = tokio::io::BufReader::new(stream);
            let read = async {
                reader.read_line(&mut line).await?;
                reader.read_line(&mut token).await
            };
            let _ = tokio::time::timeout(std::time::Duration::from_secs(1), read).await;
            let given = |s: &str| Some(s.trim().to_owned()).filter(|s| !s.is_empty());
            let token = given(&token);
            message = if let Some(q) = line.strip_prefix(ASK) {
                Message::AskNow(q.trim().to_owned(), token)
            } else if line.starts_with(TAKE_OVER) {
                match reader.into_inner().into_std() {
                    Ok(s) => Message::HandOver(Arc::new(s), token),
                    Err(_) => Message::Show(None, token),
                }
            } else {
                Message::Show(given(&line), token)
            };
        }
        Some((message, Some(listener)))
    })
}

/// What went wrong, as the person reads it.
fn said(e: &anyhow::Error) -> String {
    match e.downcast_ref::<iliada_assistant::api::CantConnect>() {
        Some(c) => iliada_settings::fl!("homer-cant-connect", who = c.0),
        None => format!("{e:#}"),
    }
}

fn ago(t: u64) -> String {
    iliada_settings::ago(t)
}

impl App {
    fn settings_ok(&self) -> Option<&AssistantSettings> {
        self.settings.as_ref().and_then(|s| s.as_ref().ok())
    }

    /// Brings this window to the front. The compositor lets a window do so
    /// with the token of the start that asked for it.
    fn come_forward(&self, token: Option<String>) -> Task<Message> {
        use cosmic::iced::platform_specific::shell::commands::activation;
        match (self.core.main_window_id(), token) {
            (Some(id), Some(token)) => activation::activate(id, token),
            (Some(id), None) => cosmic::iced::window::gain_focus(id),
            (None, _) => Task::none(),
        }
    }

    /// A fresh assistant for the current conversation (continuing it).
    fn connect(&mut self) {
        self.assistant = None;
        self.errands = None;
        self.keys = keys_changed();
        let Some(settings) = self.settings_ok().cloned() else { return };
        match Assistant::new(&settings) {
            Ok(mut a) => {
                self.converses = a.converses();
                a.set_conversation(&self.conversation.id);
                // A Terminal conversation goes on in its folder.
                if let Some(dir) = self.conversation.source.cwd().map(std::path::Path::new).filter(|d| d.is_dir()) {
                    a.set_workdir(dir);
                }
                if !self.conversation.messages.is_empty() {
                    a.restore(self.conversation.messages.clone(), &self.conversation.model);
                }
                self.errands = Some(a.errands());
                self.assistant = Some(Arc::new(Mutex::new(a)));
            }
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
    }

    fn model(&self) -> String {
        self.settings_ok().map(|s| s.model.clone()).unwrap_or_default()
    }

    fn start_conversation(&mut self, c: Conversation) -> Task<Message> {
        self.spent_before = c.spent;
        self.conversation = c;
        self.approval = None;
        self.waiting.clear();
        self.writing = None;
        self.written = None;
        self.page = Page::Chat;
        self.connect();
        self.rebuild_nav();
        Task::batch([self.to_end(), widget::text_input::focus(self.field.clone())])
    }

    fn save(&mut self) {
        if self.conversation.lines.is_empty() {
            return;
        }
        if let Err(e) = self.conversation.save() {
            self.notice = Some(iliada_settings::fl!("homer-save-failed", error = format!("{e:#}")));
        }
        if !self.panel {
            self.conversations = Conversation::list();
            self.rebuild_nav();
        }
    }

    fn rebuild_nav(&mut self) {
        if self.panel {
            return;
        }
        self.nav.clear();
        let new = self
            .nav
            .insert()
            .text(iliada_settings::fl!("homer-new"))
            .icon(widget::icon::from_name("list-add-symbolic"))
            .data(Nav::New);
        if self.page == Page::Chat && self.conversation.lines.is_empty() {
            new.activate();
        }
        let act = self
            .nav
            .insert()
            .text(iliada_settings::fl!("homer-activity"))
            .icon(widget::icon::from_name("document-open-recent-symbolic"))
            .data(Nav::Activity);
        if self.page == Page::Activity {
            act.activate();
        }
        let open = (self.page == Page::Chat).then_some(self.conversation.id.as_str());
        let list: Vec<Summary> = if self.query.trim().is_empty() {
            self.conversations.clone()
        } else {
            self.conversations.iter().filter(|c| c.matches(&self.query)).cloned().collect()
        };
        let searching = !self.query.trim().is_empty();
        if searching && list.is_empty() {
            self.nav.insert().text(iliada_settings::fl!("homer-no-match")).data(Nav::Heading).divider_above(true);
        }
        if !ConversationStore::open().keeps() {
            self.nav
                .insert()
                .text(iliada_settings::fl!("homer-history-off"))
                .icon(widget::icon::from_name("security-high-symbolic"))
                .data(Nav::Heading)
                .divider_above(true);
        }
        let s = sections(list);
        let add = |nav: &mut nav_bar::Model, c: &Summary| {
            let e = nav.insert().text(c.title.clone()).data(Nav::Conversation(c.id.clone()));
            if open == Some(c.id.as_str()) {
                e.activate();
            }
        };
        if !s.chats.is_empty() {
            self.nav
                .insert()
                .text(iliada_settings::fl!("homer-chats"))
                .icon(widget::icon::from_name("chat-symbolic"))
                .data(Nav::Heading)
                .divider_above(true);
            for c in &s.chats {
                add(&mut self.nav, c);
            }
        }
        for (dir, list) in &s.terminal {
            self.nav
                .insert()
                .text(iliada_settings::fl!("homer-terminal", dir = short_path(dir)))
                .icon(widget::icon::from_name("utilities-terminal-symbolic"))
                .data(Nav::Heading)
                .divider_above(true);
            for c in list {
                add(&mut self.nav, c);
            }
        }
        if !s.tasks.is_empty() {
            // Folded away unless asked for (or searched for, or open).
            let shown = self.show_tasks || searching || s.tasks.iter().any(|c| open == Some(c.id.as_str()));
            self.nav
                .insert()
                .text(iliada_settings::fl!(
                    "homer-tasks",
                    count = s.tasks.len().to_string(),
                    mark = if shown { "▾" } else { "▸" }
                ))
                .icon(widget::icon::from_name("object-select-symbolic"))
                .data(Nav::Tasks)
                .divider_above(true);
            if shown {
                for c in &s.tasks {
                    add(&mut self.nav, c);
                }
            }
        }
    }

    fn ask(&mut self, text: String) -> Task<Message> {
        let Some(assistant) = self.assistant.clone() else { return Task::none() };
        self.busy = true;
        self.written = None;
        self.notice = None;
        self.conversation.lines.push(Line::new(LineKind::You, text.clone()));
        // What happened outside the conversation (an undo) goes to the model
        // with the question; the transcript already shows it as a note.
        let pending = std::mem::take(&mut self.conversation.pending);
        let text = if pending.is_empty() {
            text
        } else {
            format!("(Since your last answer: {}.)\n\n{text}", pending.join("; "))
        };
        self.save();
        let (tx, rx) = mpsc::unbounded_channel::<Message>();
        enum S {
            Start(String, mpsc::UnboundedReceiver<Message>),
            Run(mpsc::UnboundedReceiver<Message>),
        }
        let stream = futures_util::stream::unfold(S::Start(text, rx), move |s| {
            let (assistant, tx) = (assistant.clone(), tx.clone());
            async move {
                let mut rx = match s {
                    S::Run(rx) => rx,
                    S::Start(text, rx) => {
                        tokio::spawn(async move {
                            let ui = Window { tx: tx.clone() };
                            let mut a = assistant.lock().await;
                            let r = a.send(&text, &ui).await.map_err(|e| said(&e));
                            let _ = tx.send(Message::Reply(r, a.spent(), a.messages().to_vec()));
                        });
                        rx
                    }
                };
                let m = rx.recv().await?;
                let done = matches!(m, Message::Reply(..));
                // After the reply the stream ends (the sender side is dropped too).
                Some((m, if done { S::Run(mpsc::unbounded_channel().1) } else { S::Run(rx) }))
            }
        });
        Task::batch([cosmic::task::stream(stream), self.to_end()])
    }

    /// Asked while he is busy: a plain request is done right away, the rest
    /// waits for its turn.
    fn ask_meanwhile(&mut self, text: String) -> Task<Message> {
        let errands = self.errands.clone().filter(|_| iliada_assistant::quick::parse(&text).is_some());
        self.waiting.push(Waiting { text: text.clone(), at_once: errands.is_some() });
        let run = match errands {
            Some(errands) => cosmic::task::future(async move {
                let done = errands.run(&text).await.map(|d| (d.note(), d.result.map_err(|e| said(&e))));
                Message::Errand(text, done)
            }),
            None => Task::none(),
        };
        Task::batch([run, self.to_end()])
    }

    /// The first message still waiting for him, if any.
    fn next_waiting(&mut self) -> Task<Message> {
        match self.waiting.iter().position(|w| !w.at_once) {
            Some(i) => {
                let next = self.waiting.remove(i);
                self.ask(next.text)
            }
            None => Task::none(),
        }
    }

    /// Lines about something done while he was busy with something else.
    fn add_meanwhile<const N: usize>(&mut self, new: [Line; N]) {
        let lines = &mut self.conversation.lines;
        let answer = self.writing.or(self.written.filter(|i| i + 1 == lines.len()));
        let at = meanwhile_at(lines, answer);
        lines.splice(at..at, new);
        for i in [&mut self.writing, &mut self.written].into_iter().flatten().filter(|i| **i >= at) {
            *i += N;
        }
    }

    /// Keep the newest message in view.
    fn to_end(&self) -> Task<Message> {
        snap_to(self.scroll.clone(), RelativeOffset::END.into())
    }

    fn load_activity(&self) -> Task<Message> {
        cosmic::task::future(async {
            let changes = tokio::task::spawn_blocking(|| iliada_system::changes(30).map_err(|e| format!("{e:#}")))
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
            Message::Loaded(iliada_assistant::activity(50), changes)
        })
    }

    fn bubble<'a>(&'a self, line: &'a Line) -> Element<'a, Message> {
        let spacing = cosmic::theme::spacing();
        let (text, mine, class): (String, bool, cosmic::theme::Container) = match line.kind {
            LineKind::You => (line.text.clone(), true, cosmic::theme::Container::custom(yours)),
            LineKind::Assistant => (plain(&line.text), false, cosmic::theme::Container::Primary),
            LineKind::Note => {
                return widget::row::with_capacity(2)
                    .push(widget::icon::from_name("emblem-system-symbolic").size(14).icon())
                    .push(widget::text::caption(line.text.as_str()))
                    .spacing(spacing.space_xxs)
                    .align_y(Alignment::Center)
                    .into();
            }
            LineKind::Error => (line.text.clone(), false, cosmic::theme::Container::Primary),
        };
        let b = widget::container(widget::text::body(text)).padding(spacing.space_s).class(class).max_width(620);
        let row = widget::row::with_capacity(2);
        if mine {
            row.push(widget::space::horizontal()).push(b).into()
        } else {
            row.push(b).push(widget::space::horizontal()).into()
        }
    }

    fn status_line(&self) -> String {
        match self.settings_ok() {
            // Off or not set up: the message above says so.
            Some(_) if !self.converses => String::new(),
            Some(s) => {
                let mode = match s.effective_mode() {
                    AssistantMode::Ask => iliada_settings::fl!("homer-asks-first"),
                    AssistantMode::Auto => iliada_settings::fl!("homer-acts"),
                };
                let full = if s.full_access {
                    format!(" · {}", iliada_settings::fl!("homer-full-access"))
                } else {
                    String::new()
                };
                let spent = self.conversation.spent;
                let cost = if spent > 0.0 { format!(" · ${spent:.4}") } else { String::new() };
                format!("{} · {mode}{full}{cost}", model_name(&s.model))
            }
            None => String::new(),
        }
    }

    /// Off or not set up: say so, with the way to fix it.
    fn not_ready(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let off = matches!(&self.settings, Some(Ok(s)) if !s.enabled);
        let no_key = |s: &AssistantSettings| iliada_assistant::api::load_key(Provider::of(&s.model)).is_none();
        let text = match (&self.notice, off) {
            (_, true) => iliada_settings::fl!("homer-off"),
            _ if self.assistant.is_some() || self.settings_ok().is_some_and(no_key) => {
                iliada_settings::fl!("homer-needs-key")
            }
            (Some(n), false) => n.clone(),
            (None, false) => iliada_settings::fl!("homer-not-ready"),
        };
        widget::row::with_capacity(2)
            .push(widget::text::body(text).width(Length::Fill))
            .push(widget::button::suggested(iliada_settings::fl!("homer-set-up")).on_press(Message::OpenSettings))
            .spacing(spacing.space_s)
            .align_y(Alignment::Center)
            .into()
    }

    /// The conversation: welcome and suggestions when empty, the lines, an
    /// approval card or "Working on it…".
    fn transcript(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let lines = &self.conversation.lines;
        let mut col = widget::column::with_capacity(lines.len() + 3).spacing(spacing.space_s);
        if lines.is_empty() && self.assistant.is_none() && self.settings.is_some() && !self.panel {
            // Off or not set up: who Homer is, above the way to turn him on.
            col = col.push(
                widget::column::with_capacity(3)
                    .push(widget::icon::from_name("org.iliada.Assistant").size(96).icon())
                    .push(widget::text::title3(iliada_settings::fl!("homer")))
                    .push(
                        widget::text::body(iliada_settings::fl!("use-homer-desc"))
                            .width(Length::Fill)
                            .align_x(Alignment::Center),
                    )
                    .spacing(spacing.space_s)
                    .align_x(Alignment::Center)
                    .width(Length::Fill),
            );
        }
        if lines.is_empty() && self.assistant.is_some() {
            if !self.panel {
                col = col.push(
                    widget::column::with_capacity(2)
                        .push(widget::icon::from_name("org.iliada.Assistant").size(72).icon())
                        .push(widget::text::title3(iliada_settings::fl!("homer-welcome")))
                        .spacing(spacing.space_s)
                        .align_x(Alignment::Center)
                        .width(Length::Fill),
                );
            }
            col = col.push(if self.converses {
                widget::text::body(iliada_settings::fl!("homer-intro")).into()
            } else {
                self.not_ready()
            });
            let firefox = std::path::Path::new("/Applications/Firefox.app").exists();
            let chips: Vec<Element<_>> = suggestions(cosmic::theme::is_dark(), firefox)
                .into_iter()
                // Only what he can do as he is.
                .filter(|s| self.converses || iliada_assistant::quick::parse(s).is_some())
                .map(|s| {
                    let label = s.clone();
                    widget::button::standard(label).on_press(Message::Suggest(s)).into()
                })
                .collect();
            col = col.push(widget::flex_row(chips).row_spacing(spacing.space_xs).column_spacing(spacing.space_xs));
        }
        for l in lines {
            col = col.push(self.bubble(l));
        }
        if let Some((action, _)) = &self.approval {
            col = col.push(
                widget::container(
                    widget::column::with_capacity(2)
                        .push(widget::text::heading(iliada_settings::fl!("homer-may-i", action = action.as_str())))
                        .push(
                            widget::row::with_capacity(2)
                                .push(
                                    widget::button::standard(iliada_settings::fl!("dont-allow"))
                                        .on_press(Message::Answer(false)),
                                )
                                .push(
                                    widget::button::suggested(iliada_settings::fl!("allow"))
                                        .on_press(Message::Answer(true)),
                                )
                                .spacing(spacing.space_s),
                        )
                        .spacing(spacing.space_s),
                )
                .padding(spacing.space_s)
                .class(cosmic::theme::Container::Card)
                .width(Length::Fill),
            );
        } else if self.busy && self.writing.is_none() {
            col = col.push(
                widget::row::with_capacity(2)
                    .push(widget::progress_bar::circular::Circular::new().size(18.0))
                    .push(widget::text::caption(iliada_settings::fl!("homer-working-on")))
                    .spacing(spacing.space_xs)
                    .align_y(Alignment::Center),
            );
        }
        // Asked while he was busy: under "Working on it…" until it is their turn.
        for w in &self.waiting {
            col = col.push(
                widget::row::with_capacity(2).push(widget::space::horizontal()).push(
                    widget::container(widget::text::body(w.text.as_str()))
                        .padding([spacing.space_xs, spacing.space_s])
                        .class(cosmic::theme::Container::custom(yours)),
                ),
            );
        }
        // Room for the scroll bar beside the messages.
        let col = widget::container(col).padding([0, spacing.space_s, 0, 0]);
        widget::scrollable(col).id(self.scroll.clone()).height(Length::Fill).into()
    }

    fn ask_field(&self, size: u16) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let placeholder = if self.conversation.lines.is_empty() {
            iliada_settings::fl!("homer-ask")
        } else {
            iliada_settings::fl!("homer-reply")
        };
        widget::text_input(placeholder, &self.input)
            .id(self.field.clone())
            .on_input(Message::Input)
            .on_submit(|_| Message::Send)
            .size(size)
            .padding([spacing.space_s, spacing.space_m])
            .width(Length::Fill)
            .into()
    }

    fn panel_view(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let field = if self.assistant.is_some() { self.ask_field(20) } else { self.not_ready() };
        let top = widget::row::with_capacity(2)
            .push(widget::icon::from_name("org.iliada.Assistant").size(40).icon())
            .push(field)
            .spacing(spacing.space_s)
            .align_y(Alignment::Center);
        let mut footer = widget::row::with_capacity(4)
            .push(widget::text::caption(self.status_line()))
            .push(widget::space::horizontal())
            .spacing(spacing.space_s)
            .align_y(Alignment::Center);
        if !self.conversation.lines.is_empty() && !self.busy && ConversationStore::open().keeps() {
            footer = footer
                .push(widget::button::text(iliada_settings::fl!("homer-open-in-app")).on_press(Message::OpenInApp));
        }
        let keys = if self.busy {
            iliada_settings::fl!("homer-working")
        } else if self.assistant.is_some() {
            iliada_settings::fl!("homer-enter-ask")
        } else {
            iliada_settings::fl!("homer-esc-close")
        };
        footer = footer.push(widget::text::caption(keys));
        let mut body = widget::column::with_capacity(3).push(top);
        if self.assistant.is_some() {
            body = body.push(self.transcript());
        }
        let body = body.push(footer).spacing(spacing.space_m).padding(spacing.space_l);
        widget::container(body).class(cosmic::theme::Container::custom(frosted)).into()
    }

    fn chat_view(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let bottom: Element<_> = if self.assistant.is_some() {
            widget::row::with_capacity(2)
                .push(self.ask_field(16))
                .push(
                    widget::button::icon(widget::icon::from_name("mail-send-symbolic"))
                        .on_press_maybe((!self.input.trim().is_empty()).then_some(Message::Send)),
                )
                .spacing(spacing.space_xs)
                .align_y(Alignment::Center)
                .into()
        } else {
            self.not_ready()
        };
        let mut col = widget::column::with_capacity(5).spacing(spacing.space_s);
        if self.confirm_clear {
            col = col.push(self.confirm_clear_card());
        }
        if let Some(n) = self.notice.as_ref().filter(|_| self.assistant.is_some()) {
            col = col.push(self.banner(n));
        }
        col.push(self.transcript())
            .push(bottom)
            .push(widget::text::caption(self.status_line()))
            .padding([spacing.space_s, spacing.space_l])
            .max_width(900)
            .into()
    }

    fn confirm_clear_card(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        widget::container(
            widget::row::with_capacity(3)
                .push(
                    widget::text::body(iliada_settings::fl!(
                        "homer-delete-all",
                        count = self.conversations.len().to_string()
                    ))
                    .width(Length::Fill),
                )
                .push(widget::button::standard(iliada_settings::fl!("cancel")).on_press(Message::CancelClear))
                .push(
                    widget::button::destructive(iliada_settings::fl!("homer-delete-all-button"))
                        .on_press(Message::ClearAllConfirmed),
                )
                .spacing(spacing.space_s)
                .align_y(Alignment::Center),
        )
        .padding([spacing.space_xxs, spacing.space_s])
        .class(cosmic::theme::Container::Card)
        .width(Length::Fill)
        .into()
    }

    fn banner<'a>(&self, text: &'a str) -> Element<'a, Message> {
        let spacing = cosmic::theme::spacing();
        widget::container(
            widget::row::with_capacity(2)
                .push(widget::text::body(text).width(Length::Fill))
                .push(widget::button::icon(widget::icon::from_name("window-close-symbolic")).on_press(Message::Dismiss))
                .align_y(Alignment::Center),
        )
        .padding([spacing.space_xxs, spacing.space_s])
        .class(cosmic::theme::Container::Card)
        .width(Length::Fill)
        .into()
    }

    fn activity_view(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let mut items: Vec<Element<_>> = Vec::new();
        if let Some(n) = &self.notice {
            items.push(self.banner(n));
        }
        let mut done = settings::section().title(iliada_settings::fl!("homer-what-did"));
        if self.activity.is_empty() {
            done = done
                .add(settings::item_row(vec![widget::text::body(iliada_settings::fl!("homer-nothing-yet")).into()]));
        }
        for (i, a) in self.activity.iter().enumerate() {
            let outcome = match a.outcome.as_str() {
                "done" => iliada_settings::fl!("homer-done"),
                "failed" => iliada_settings::fl!("homer-failed"),
                "declined" => iliada_settings::fl!("homer-declined"),
                "undone" => iliada_settings::fl!("homer-undone"),
                other => other.to_owned(),
            };
            let first = a.action.lines().next().unwrap_or("").to_owned();
            let mut controls = widget::row::with_capacity(2).spacing(spacing.space_xs).align_y(Alignment::Center);
            if let Some(id) = a.conversation.clone().filter(|id| self.conversations.iter().any(|c| &c.id == id)) {
                controls = controls
                    .push(widget::button::text(iliada_settings::fl!("homer-conversation")).on_press(Message::Open(id)));
            }
            if a.can_undo {
                let free = self.undoing.is_none() && !self.busy;
                let label = if self.undoing == Some(i) {
                    iliada_settings::fl!("homer-undoing")
                } else {
                    iliada_settings::fl!("homer-undo")
                };
                controls =
                    controls.push(widget::button::standard(label).on_press_maybe(free.then_some(Message::Undo(i))));
            }
            done = done.add(
                settings::item::builder(first).description(format!("{} · {outcome}", ago(a.time))).control(controls),
            );
        }
        items.push(done.into());
        let mut changes = settings::section().title(iliada_settings::fl!("homer-changes"));
        match &self.changes {
            None => {
                changes =
                    changes.add(settings::item_row(vec![widget::text::body(iliada_settings::fl!("loading")).into()]))
            }
            Some(Err(e)) => changes = changes.add(settings::item_row(vec![widget::text::body(e.clone()).into()])),
            Some(Ok(list)) => {
                for c in list {
                    changes = changes.add(
                        settings::item::builder(c.what.clone())
                            .description(ago(c.time))
                            .control(widget::text::body("")),
                    );
                }
            }
        }
        items.push(
            widget::column::with_capacity(2)
                .push(widget::text::caption(iliada_settings::fl!("homer-changes-note")))
                .push(changes)
                .spacing(spacing.space_xxs)
                .into(),
        );
        widget::scrollable(settings::view_column(items).padding([spacing.space_s, spacing.space_l])).into()
    }
}

impl cosmic::Application for App {
    type Executor = executor::Default;
    type Flags = Flags;
    type Message = Message;
    const APP_ID: &'static str = "org.iliada.Assistant";

    fn core(&self) -> &Core {
        &self.core
    }
    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, flags: Flags) -> (Self, Task<Message>) {
        let source = match (flags.panel, flags.search) {
            (true, true) => Source::Search,
            (true, false) => Source::Panel,
            (false, _) => Source::App,
        };
        let conversation = flags
            .open
            .as_deref()
            .and_then(|id| Conversation::load(id).ok())
            .unwrap_or_else(|| Conversation::from_source("", source.clone()));
        let mut app = App {
            core,
            panel: flags.panel,
            settings: None,
            assistant: None,
            converses: false,
            errands: None,
            waiting: Vec::new(),
            keys: [None; 2],
            spent_before: conversation.spent,
            conversation,
            input: String::new(),
            busy: false,
            approval: None,
            writing: None,
            written: None,
            page: Page::Chat,
            nav: nav_bar::Model::default(),
            conversations: if flags.panel { Vec::new() } else { Conversation::list() },
            query: String::new(),
            show_tasks: false,
            confirm_clear: false,
            source,
            activity: Vec::new(),
            changes: None,
            undoing: None,
            notice: None,
            scroll: widget::Id::unique(),
            field: widget::Id::unique(),
            search: widget::Id::unique(),
            was_front: false,
            pending: flags.ask.clone().filter(|q| !q.trim().is_empty()),
        };
        if app.panel {
            // A panel, not a document window: no title bar, and its own
            // see-through background (frosted glass, on by default).
            app.core.window.show_headerbar = false;
            app.core.window.content_container = false;
        }
        app.rebuild_nav();
        let title = match app.core.main_window_id() {
            Some(id) => app.set_window_title(iliada_settings::fl!("homer"), id),
            None => Task::none(),
        };
        let load = cosmic::task::future(async { Message::Ready(read_settings().await) });
        let focus = widget::text_input::focus(app.field.clone());
        (app, Task::batch([title, load, focus]))
    }

    fn nav_model(&self) -> Option<&nav_bar::Model> {
        (!self.panel).then_some(&self.nav)
    }

    fn on_nav_select(&mut self, id: nav_bar::Id) -> Task<Message> {
        match self.nav.data::<Nav>(id).cloned() {
            Some(Nav::New) => self.update(Message::NewConversation),
            Some(Nav::Activity) => self.update(Message::ShowActivity),
            Some(Nav::Conversation(c)) => self.update(Message::Open(c)),
            Some(Nav::Tasks) => self.update(Message::ToggleTasks),
            // Keep the open conversation highlighted.
            Some(Nav::Heading) | None => {
                self.rebuild_nav();
                Task::none()
            }
        }
    }

    fn header_start(&self) -> Vec<Element<'_, Message>> {
        if self.panel {
            return Vec::new();
        }
        // The clear button only once there is something to clear.
        let mut search = widget::search_input(iliada_settings::fl!("homer-search"), &self.query)
            .id(self.search.clone())
            .on_input(Message::Search)
            .width(Length::Fixed(240.0));
        if !self.query.is_empty() {
            search = search.on_clear(Message::Search(String::new()));
        }
        vec![search.into()]
    }

    fn header_end(&self) -> Vec<Element<'_, Message>> {
        if self.panel {
            return Vec::new();
        }
        let mut end = Vec::new();
        if !self.conversations.is_empty() {
            end.push(
                widget::tooltip(
                    widget::button::icon(widget::icon::from_name("edit-clear-all-symbolic"))
                        .on_press_maybe((!self.busy).then_some(Message::ClearAll)),
                    widget::text::body(iliada_settings::fl!("homer-clear-history")),
                    widget::tooltip::Position::Bottom,
                )
                .into(),
            );
        }
        if self.page != Page::Chat || self.conversation.lines.is_empty() {
            return end;
        }
        end.extend([widget::tooltip(
            widget::button::icon(widget::icon::from_name("edit-delete-symbolic"))
                .on_press_maybe((!self.busy).then_some(Message::DeleteConversation)),
            widget::text::body(iliada_settings::fl!("homer-delete-this")),
            widget::tooltip::Position::Bottom,
        )
        .into()]);
        end
    }

    /// ⌘F or Ctrl+F: the search over the conversations.
    fn on_search(&mut self) -> Task<Message> {
        if self.panel { Task::none() } else { widget::text_input::focus(self.search.clone()) }
    }

    fn on_escape(&mut self) -> Task<Message> {
        self.update(Message::EndSearch)
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![Subscription::run(show_requests)];
        subs.push(cosmic::iced::event::listen_with(|event, _status, _window| {
            matches!(event, cosmic::iced::Event::Window(cosmic::iced::window::Event::Focused)).then_some(Message::Front)
        }));
        if self.settings.is_some() && self.assistant.is_none() {
            // Being set up in Settings, perhaps right beside this window.
            subs.push(cosmic::iced::time::every(std::time::Duration::from_secs(2)).map(|_| Message::Look));
        }
        if self.panel {
            subs.push(cosmic::iced::event::listen_with(|event, _status, _window| match event {
                cosmic::iced::Event::Keyboard(cosmic::iced::keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                }) => Some(Message::Close),
                _ => None,
            }));
        } else {
            subs.push(cosmic::iced::event::listen_with(|event, status, _window| match event {
                cosmic::iced::Event::Keyboard(cosmic::iced::keyboard::Event::KeyPressed { key, .. }) => {
                    box_took_esc(&key, status).then_some(Message::EndSearch)
                }
                _ => None,
            }));
        }
        Subscription::batch(subs)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Ready(s) => {
                self.settings = Some(s);
                if self.conversation.model.is_empty() {
                    self.conversation.model = self.model();
                }
                self.connect();
                if let Some(q) = self.pending.take() {
                    return self.update(Message::AskNow(q, None));
                }
                // Off or not set up, the panel has one line to show: as
                // tall as that, not an empty box.
                if self.panel
                    && let Some(id) = self.core.main_window_id()
                {
                    let height = if self.assistant.is_some() { PANEL_HEIGHT } else { 132.0 };
                    let resize = cosmic::iced::window::resize(id, Size::new(PANEL_WIDTH, height));
                    return Task::batch([resize, self.to_end()]);
                }
                return self.to_end();
            }
            Message::Look => {
                if self.settings.is_some() && !self.busy {
                    return cosmic::task::future(async { Message::Looked(read_settings().await) });
                }
            }
            Message::Front => {
                let look = self.update(Message::Look);
                // The first time only: asked for at the start, it came before
                // the window on a busy computer, and what was typed was lost.
                if std::mem::replace(&mut self.was_front, true) || self.page != Page::Chat {
                    return look;
                }
                return Task::batch([look, widget::text_input::focus(self.field.clone())]);
            }
            Message::Looked(s) => {
                let was_ready = self.assistant.is_some();
                let changed =
                    !matches!((self.settings_ok(), &s), (Some(a), Ok(b)) if a == b) || self.keys != keys_changed();
                // Not in the middle of an answer; and a service that is slow
                // to say does not take Homer away.
                if self.busy || (was_ready && (!changed || s.is_err())) {
                    return Task::none();
                }
                if !was_ready {
                    self.notice = None;
                }
                if self.conversation.messages.is_empty() {
                    self.conversation.model.clear();
                }
                self.spent_before = self.conversation.spent;
                let ready = self.update(Message::Ready(s));
                return match (was_ready, self.assistant.is_some()) {
                    (false, true) => Task::batch([ready, widget::text_input::focus(self.field.clone())]),
                    (false, false) => Task::none(),
                    _ => ready,
                };
            }
            Message::Input(t) => self.input = t,
            Message::Send => {
                let text = self.input.trim().to_owned();
                if !text.is_empty() && self.assistant.is_some() {
                    self.input.clear();
                    return if self.busy { self.ask_meanwhile(text) } else { self.ask(text) };
                }
            }
            Message::Errand(text, done) => {
                let Some(i) = self.waiting.iter().position(|w| w.at_once && w.text == text) else {
                    return Task::none();
                };
                let Some((note, answer)) = done else {
                    // The model may know more about it: it waits for its turn.
                    self.waiting[i].at_once = false;
                    return if self.busy { Task::none() } else { self.next_waiting() };
                };
                self.waiting.remove(i);
                if self.converses {
                    self.conversation.pending.push(format!("I also asked \"{text}\": {note}"));
                }
                let answer = match answer {
                    Ok(t) => Line::new(LineKind::Assistant, t),
                    Err(e) => Line::new(LineKind::Error, e),
                };
                self.add_meanwhile([Line::new(LineKind::You, text), Line::new(LineKind::Note, note), answer]);
                self.save();
                return self.to_end();
            }
            Message::Suggest(text) => {
                if !self.busy && self.assistant.is_some() {
                    return self.ask(text);
                }
            }
            Message::Note(n) => {
                let lines = &mut self.conversation.lines;
                // "✓ Install Firefox" replaces "Install Firefox…".
                if let Some(last) = lines.last().filter(|l| l.kind == LineKind::Note)
                    && let Some(action) = last.text.strip_suffix('…')
                    && (n.strip_prefix("✓ ") == Some(action)
                        || n.strip_prefix("✗ ").is_some_and(|rest| rest.starts_with(action)))
                {
                    lines.pop();
                }
                lines.push(Line::new(LineKind::Note, n));
                return self.to_end();
            }
            Message::Piece(piece) => {
                let lines = &mut self.conversation.lines;
                let i = match self.writing {
                    Some(i) => i,
                    None => {
                        lines.push(Line::new(LineKind::Assistant, ""));
                        self.writing = Some(lines.len() - 1);
                        lines.len() - 1
                    }
                };
                if let Some(l) = lines.get_mut(i) {
                    l.text.push_str(if l.text.is_empty() { piece.trim_start() } else { &piece });
                }
                return self.to_end();
            }
            Message::PieceEnd => {
                let lines = &mut self.conversation.lines;
                if let Some(i) = self.writing.take() {
                    if i + 1 == lines.len() && lines[i].kind == LineKind::Assistant && lines[i].text.trim().is_empty() {
                        lines.pop();
                    } else {
                        self.written = Some(i);
                    }
                }
            }
            Message::Approve(action, pending) => {
                self.approval = Some((action, pending));
                return self.to_end();
            }
            Message::Answer(allow) => {
                if let Some((action, pending)) = self.approval.take() {
                    if let Some(tx) = pending.lock().expect("approval lock").take() {
                        let _ = tx.send(allow);
                    }
                    if !allow {
                        self.conversation.lines.push(Line::new(
                            LineKind::Note,
                            iliada_settings::fl!("homer-did-not-allow", action = action.as_str()),
                        ));
                    }
                }
                return self.to_end();
            }
            Message::Reply(r, spent, messages) => {
                self.busy = false;
                self.writing = None;
                let lines = &mut self.conversation.lines;
                match r {
                    // Already written out as it came: the whole answer replaces it.
                    Ok(t) if self.written.is_some_and(|i| i + 1 == lines.len()) => {
                        if let Some(last) = lines.last_mut() {
                            *last = Line::new(LineKind::Assistant, t);
                        }
                    }
                    Ok(t) if t.is_empty() => {}
                    Ok(t) => lines.push(Line::new(LineKind::Assistant, t)),
                    Err(e) => lines.push(Line::new(LineKind::Error, e)),
                }
                self.conversation.messages = messages;
                self.conversation.spent = self.spent_before + spent;
                self.conversation.model = self.model();
                self.save();
                let next = self.next_waiting();
                return Task::batch([self.to_end(), widget::text_input::focus(self.field.clone()), next]);
            }
            Message::OpenSettings => {
                use cosmic::iced::platform_specific::shell::commands::activation;
                let window = self.core.main_window_id();
                return activation::request_token(Some(Self::APP_ID.to_owned()), window)
                    .map(|token| cosmic::Action::App(Message::OpenSettingsWith(token)));
            }
            Message::OpenSettingsWith(token) => {
                let mut settings = std::process::Command::new("iliada-settings");
                settings.arg("homer");
                if let Some(token) = token {
                    settings.env("XDG_ACTIVATION_TOKEN", token);
                }
                let _ = settings.spawn();
            }
            Message::NewConversation => {
                if self.busy {
                    self.rebuild_nav();
                    return Task::none();
                }
                return self.start_conversation(Conversation::from_source(&self.model(), self.source.clone()));
            }
            Message::Open(id) => {
                if self.busy {
                    self.notice = Some(iliada_settings::fl!("homer-wait"));
                    self.rebuild_nav();
                    return Task::none();
                }
                if id == self.conversation.id && self.page == Page::Chat {
                    return Task::none();
                }
                match Conversation::load(&id) {
                    Ok(c) => return self.start_conversation(c),
                    Err(e) => self.notice = Some(format!("{e:#}")),
                }
            }
            Message::DeleteConversation => {
                if !self.busy {
                    let _ = Conversation::delete(&self.conversation.id);
                    self.conversations = Conversation::list();
                    return self.start_conversation(Conversation::from_source(&self.model(), self.source.clone()));
                }
            }
            Message::OpenInApp => {
                // In the middle of something the panel stays, and one Homer is enough.
                if self.busy {
                    self.notice = Some(iliada_settings::fl!("homer-wait"));
                    return Task::none();
                }
                self.save();
                let _ =
                    std::process::Command::new("iliada-assistant-app").args(["--open", &self.conversation.id]).spawn();
                return self.update(Message::Close);
            }
            Message::ShowActivity => {
                self.page = Page::Activity;
                self.notice = None;
                self.rebuild_nav();
                return self.load_activity();
            }
            Message::Loaded(activity, changes) => {
                self.activity = activity;
                self.changes = Some(changes);
            }
            Message::Undo(i) => {
                if let Some(a) = self.activity.get(i).cloned() {
                    self.undoing = Some(i);
                    return cosmic::task::future(async move {
                        let r = iliada_assistant::undo(&a).await.map_err(|e| format!("{e:#}"));
                        Message::Undone(r, a.conversation.clone())
                    });
                }
            }
            Message::Undone(r, from) => {
                // The open conversation got a note about it: show it, and
                // keep it when this conversation is saved next.
                if from.as_deref() == Some(self.conversation.id.as_str())
                    && let Ok(c) = Conversation::load(&self.conversation.id)
                {
                    self.conversation.lines = c.lines;
                    self.conversation.pending = c.pending;
                }
                self.undoing = None;
                self.notice = Some(match r {
                    Ok(what) => iliada_settings::fl!("homer-undone-what", what = what.as_str()),
                    Err(e) => iliada_settings::fl!("homer-undo-failed", error = e.to_string()),
                });
                return self.load_activity();
            }
            Message::Dismiss => self.notice = None,
            Message::Search(q) => {
                self.query = q;
                self.rebuild_nav();
            }
            Message::EndSearch => {
                if !self.query.is_empty() {
                    self.query.clear();
                    self.rebuild_nav();
                    return widget::text_input::focus(self.field.clone());
                }
            }
            Message::ToggleTasks => {
                self.show_tasks = !self.show_tasks;
                self.rebuild_nav();
            }
            Message::ClearAll => {
                self.confirm_clear = true;
                self.page = Page::Chat;
                self.rebuild_nav();
            }
            Message::CancelClear => self.confirm_clear = false,
            Message::ClearAllConfirmed => {
                self.confirm_clear = false;
                if !self.busy {
                    if let Err(e) = ConversationStore::open().clear() {
                        self.notice = Some(iliada_settings::fl!("homer-clear-failed", error = format!("{e:#}")));
                    }
                    self.conversations = Conversation::list();
                    return self.start_conversation(Conversation::from_source(&self.model(), self.source.clone()));
                }
            }
            Message::Close => {
                // Never in the middle of an action: it would be cut off.
                if !self.busy {
                    if let Some(p) = socket_path(self.panel) {
                        let _ = std::fs::remove_file(p);
                    }
                    std::process::exit(0);
                }
            }
            Message::AskNow(q, token) => {
                let mut tasks = vec![self.come_forward(token)];
                if self.assistant.is_some() && !self.busy {
                    // In the app a question from elsewhere is a conversation
                    // of its own, not the next line of the one being read.
                    if !self.panel && (self.page != Page::Chat || !self.conversation.lines.is_empty()) {
                        let new = Conversation::from_source(&self.model(), self.source.clone());
                        tasks.push(self.start_conversation(new));
                    }
                    tasks.push(self.ask(q));
                } else if self.settings.is_none() {
                    // Not ready yet: asked once it is.
                    self.pending = Some(q);
                } else {
                    // Busy, or no Homer: the question waits in the field.
                    self.input = q;
                    if self.page != Page::Chat {
                        self.page = Page::Chat;
                        self.rebuild_nav();
                    }
                    tasks.push(widget::text_input::focus(self.field.clone()));
                }
                return Task::batch(tasks);
            }
            Message::Show(open, token) => {
                let mut tasks = Vec::new();
                if let Some(id) = open {
                    tasks.push(self.update(Message::Open(id)));
                }
                tasks.push(self.come_forward(token));
                tasks.push(widget::text_input::focus(self.field.clone()));
                return Task::batch(tasks);
            }
            Message::HandOver(caller, token) => {
                use std::io::Write;
                let _ = caller.set_nonblocking(false);
                // With history off nothing is saved for the app to go on
                // with: the panel keeps its conversation.
                let only_here = !self.conversation.lines.is_empty() && !ConversationStore::open().keeps();
                if self.busy || only_here {
                    let _ = writeln!(&*caller, "{BUSY}");
                    return self.come_forward(token);
                }
                self.save();
                let id = if self.conversation.lines.is_empty() { "" } else { self.conversation.id.as_str() };
                let _ = writeln!(&*caller, "{id}");
                return self.update(Message::Close);
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        if self.panel {
            return self.panel_view();
        }
        let content = match self.page {
            Page::Chat => self.chat_view(),
            Page::Activity => self.activity_view(),
        };
        widget::container(content).center_x(Length::Fill).height(Length::Fill).into()
    }
}

/// The panel's background: the window color, see-through over the blurred
/// desktop when frosted glass is on, solid when it is off.
fn frosted(theme: &cosmic::Theme) -> widget::container::Style {
    let c = theme.cosmic();
    let bg: cosmic::iced::Color = c.background(theme.transparent).base.into();
    widget::container::Style {
        background: Some(cosmic::iced::Background::Color(bg)),
        border: cosmic::iced::Border { radius: c.radius_m().into(), width: 1.0, color: c.bg_divider().into() },
        text_color: Some(c.on_bg_color().into()),
        icon_color: Some(c.on_bg_color().into()),
        ..Default::default()
    }
}

/// What you asked: tinted with the accent color.
fn yours(theme: &cosmic::Theme) -> widget::container::Style {
    let c = theme.cosmic();
    let mut bg: cosmic::iced::Color = c.accent_color().into();
    bg.a = 0.3;
    widget::container::Style {
        background: Some(cosmic::iced::Background::Color(bg)),
        border: cosmic::iced::Border { radius: c.radius_m().into(), ..Default::default() },
        text_color: Some(c.on_bg_color().into()),
        ..Default::default()
    }
}

/// Models sometimes format answers anyway: "**Install apps**" shows as
/// "Install apps", "## Steps" as "Steps".
fn plain(text: &str) -> String {
    text.lines()
        .map(|l| {
            let trimmed = l.trim_start();
            let l = if trimmed.starts_with('#') { trimmed.trim_start_matches('#').trim_start() } else { l };
            l.replace("**", "").replace("__", "")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::{
        ASK, BUSY, Flags, Key, Line, LineKind, Named, TAKE_OVER, TakeOver, box_took_esc, meanwhile_at, show_request,
        suggestions, take_over,
    };
    use std::io::{BufRead, Write};

    #[test]
    fn esc_in_the_search_box_ends_the_search() {
        use cosmic::iced::event::Status::{Captured, Ignored};
        assert!(box_took_esc(&Key::Named(Named::Escape), Captured));
        // Nobody took it: on_escape hears of it.
        assert!(!box_took_esc(&Key::Named(Named::Escape), Ignored));
        assert!(!box_took_esc(&Key::Named(Named::Enter), Captured));
    }

    /// It was dark, and he suggested dark mode.
    #[test]
    fn he_suggests_only_what_is_not_so_already() {
        assert_ne!(suggestions(true, false)[0], suggestions(false, false)[0]);
        assert!(suggestions(false, false).contains(&iliada_settings::fl!("homer-suggest-dark")));
        assert!(!suggestions(true, true).contains(&iliada_settings::fl!("homer-suggest-dark")));
        assert!(!suggestions(true, true).contains(&iliada_settings::fl!("homer-suggest-firefox")));
    }

    #[test]
    fn a_later_start_passes_on_its_question_or_conversation() {
        let ask = Flags { panel: true, ask: Some("what time is it".into()), ..Flags::default() };
        assert_eq!(show_request(&ask), format!("{ASK}what time is it"));
        assert_eq!(show_request(&Flags { open: Some("c1".into()), ..Flags::default() }), "c1");
        assert_eq!(show_request(&Flags::default()), "");
    }

    #[test]
    fn the_app_takes_over_from_the_panel_unless_he_is_busy() {
        let dir = std::env::temp_dir().join(format!("iliada-homer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("panel.sock");
        assert_eq!(take_over(&path), TakeOver::Free(None), "no panel");
        let answers = [
            (format!("{BUSY}\n"), TakeOver::Busy),
            ("c1\n".to_owned(), TakeOver::Free(Some("c1".into()))),
            ("\n".to_owned(), TakeOver::Free(None)),
            // It closed without a word.
            (String::new(), TakeOver::Free(None)),
        ];
        for (answer, expected) in answers {
            let _ = std::fs::remove_file(&path);
            let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
            let panel = std::thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut line = String::new();
                std::io::BufReader::new(&s).read_line(&mut line).unwrap();
                (&s).write_all(answer.as_bytes()).unwrap();
                line
            });
            assert_eq!(take_over(&path), expected);
            assert_eq!(panel.join().unwrap().trim_end_matches('\n'), TAKE_OVER);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What is done meanwhile goes above the answer being written and above
    /// "Install Firefox…", which its "✓" replaces as the last line.
    #[test]
    fn what_he_does_meanwhile_leaves_the_rest_in_place() {
        let you = Line::new(LineKind::You, "install firefox");
        let doing = Line::new(LineKind::Note, "Install Firefox…");
        let answer = Line::new(LineKind::Assistant, "I am");
        assert_eq!(meanwhile_at(std::slice::from_ref(&you), None), 1);
        assert_eq!(meanwhile_at(&[you.clone(), doing.clone()], None), 1);
        assert_eq!(meanwhile_at(&[you.clone(), Line::new(LineKind::Note, "✓ Install Firefox")], None), 2);
        assert_eq!(meanwhile_at(&[you, doing, answer], Some(2)), 2);
    }

    #[test]
    fn formatting_marks_are_dropped() {
        assert_eq!(
            super::plain("## Steps\n1. **Install apps** from agora\n__done__"),
            "Steps\n1. Install apps from agora\ndone"
        );
        assert_eq!(super::plain("2 * 3 = 6"), "2 * 3 = 6");
    }
}
