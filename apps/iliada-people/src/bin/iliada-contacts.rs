//! Contacts: the people the person knows, on this computer. Those Homer adds
//! show here at once, and the other way round.
//!
//!   iliada-contacts [file.vcf]
//!
//! With a file, it asks whether to bring its people in.

use std::time::{Duration, SystemTime};

use cosmic::app::{CosmicFlags, Settings, Task};
use cosmic::dbus_activation::{self, Details};
use cosmic::dialog::file_chooser;
use cosmic::iced::platform_specific::shell::commands::activation;
use cosmic::iced::{Alignment, Length, Size, Subscription};
use cosmic::widget::{self, nav_bar, settings};
use cosmic::{ApplicationExt, Core, Element, executor};
use iliada_people::{
    Form, Person, Start, brought, changed, control, fl, initials, kind, lists, people, start, trouble,
};

/// The most people the list shows at once: the rest are found by a word.
const LISTED: usize = 300;

fn main() -> cosmic::iced::Result {
    let file = std::env::args().nth(1).unwrap_or_default();
    let asked = Some(file.as_str()).filter(|f| !f.is_empty());
    let Some(_only) = iliada_settings::one_window::claim(<App as cosmic::Application>::APP_ID, asked) else {
        return Ok(());
    };
    cosmic::app::run_single_instance::<App>(Settings::default().size(Size::new(860.0, 620.0)), Flags { file })
}

#[derive(Debug, Clone, Default)]
struct Flags {
    file: String,
}

impl CosmicFlags for Flags {
    type SubCommand = String;
    type Args = Vec<String>;
    fn action(&self) -> Option<&String> {
        Some(&self.file).filter(|f| !f.is_empty())
    }
}

#[derive(Debug, Clone)]
enum Message {
    /// Look whether someone else changed a contact.
    Look,
    /// The people that fit these words.
    Loaded(String, Result<Vec<Person>, String>),
    Search(String),
    EndSearch,
    New,
    Edit,
    Name(String),
    Field(usize, String),
    More(&'static str),
    Save,
    /// Saved, and the name it has.
    Saved(Result<String, String>),
    CloseError,
    Cancel,
    AskRemove,
    Remove(String),
    Removed(Result<String, String>),
    Copy(String),
    Write(String),
    Choose,
    Chosen(Option<String>),
    Import(String),
    Imported(Result<String, String>),
}

enum Ask {
    Remove(Person),
    Import(String),
}

struct App {
    core: Core,
    nav: nav_bar::Model,
    /// None until they are read for the first time.
    people: Option<Vec<Person>>,
    shown: Option<String>,
    /// Shown as soon as it is in the list: who was just saved.
    awaited: Option<String>,
    /// The same by id: who was chosen in Search.
    wanted: Option<String>,
    query: String,
    search: widget::Id,
    name_box: widget::Id,
    form: Option<Form>,
    ask: Option<Ask>,
    error: String,
    /// What was brought in.
    news: String,
    /// The box of the form that `error` is about.
    wrong: Option<usize>,
    busy: bool,
    seen: Option<SystemTime>,
}

impl App {
    fn load(&self) -> Task<Message> {
        let query = self.query.clone();
        cosmic::task::future(async move {
            let said = control("contacts", vec!["json-all".into(), query.clone()]).await;
            Message::Loaded(query, said.map(|json| people(&json)))
        })
    }

    /// Do what it was started for, and read the contacts.
    fn started_for(&mut self, asked: &str) -> Task<Message> {
        match start(asked) {
            Some(Start::Import(file)) => self.ask = Some(Ask::Import(file)),
            // What is being written is not lost.
            Some(Start::Show(id)) if self.form.is_none() => {
                self.wanted = Some(id);
                self.ask = None;
                self.no_error();
                self.query.clear();
            }
            _ => {}
        }
        self.load()
    }

    fn person(&self) -> Option<&Person> {
        self.people.as_ref()?.iter().find(|p| Some(&p.id) == self.shown.as_ref())
    }

    fn list(&mut self) {
        let mut nav = nav_bar::Model::default();
        let all = self.people.as_deref().unwrap_or_default();
        for p in all.iter().take(LISTED) {
            let entry = nav.insert().text(p.name.clone()).data(p.id.clone());
            if Some(&p.id) == self.shown.as_ref() {
                entry.activate();
            }
        }
        if all.len() > LISTED {
            let left = all.len() - LISTED;
            nav.insert().text(fl!("more-people", count = left));
        }
        self.nav = nav;
    }

    fn no_error(&mut self) {
        self.error.clear();
        self.news.clear();
        self.wrong = None;
    }

    fn open(&mut self, form: Form) -> Task<Message> {
        self.no_error();
        self.form = Some(form);
        widget::text_input::focus(self.name_box.clone())
    }

    /// Nobody yet, or nobody that fits.
    fn empty(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let mut col = widget::column::with_capacity(4).spacing(spacing.space_s).align_x(Alignment::Center);
        if self.people.is_none() {
            return widget::text("").into();
        }
        if !self.query.trim().is_empty() || self.people.as_ref().is_some_and(|p| !p.is_empty()) {
            let nobody = self.people.as_ref().is_some_and(Vec::is_empty);
            col = col.push(widget::text::body(if nobody { fl!("nobody-fits") } else { fl!("choose-someone") }));
        } else {
            col = col
                .push(widget::icon::from_name("org.iliada.Contacts").size(96).icon())
                .push(widget::text::title3(fl!("no-contacts")))
                .push(
                    widget::text::body(fl!("no-contacts-desc")).width(Length::Fixed(420.0)).align_x(Alignment::Center),
                )
                .push(
                    widget::row::with_capacity(2)
                        .push(widget::button::standard(fl!("import")).on_press_maybe(self.free(Message::Choose)))
                        .push(widget::button::suggested(fl!("new-contact")).on_press(Message::New))
                        .spacing(spacing.space_xs),
                );
        }
        widget::container(col).center(Length::Fill).into()
    }

    fn free(&self, message: Message) -> Option<Message> {
        (!self.busy).then_some(message)
    }

    fn card<'a>(&'a self, p: &'a Person) -> Element<'a, Message> {
        let spacing = cosmic::theme::spacing();
        let title = widget::row::with_capacity(4)
            .push(avatar(&p.name))
            .push(widget::text::title2(p.name.as_str()).width(Length::Fill))
            .push(widget::button::standard(fl!("edit")).on_press(Message::Edit))
            .push(widget::button::destructive(fl!("remove")).on_press(Message::AskRemove))
            .spacing(spacing.space_s)
            .align_y(Alignment::Center);
        let mut col = widget::column::with_capacity(2).push(title).spacing(spacing.space_m);
        if p.details.is_empty() {
            col = col.push(widget::text::body(fl!("no-details")));
        } else {
            let mut section = settings::section();
            for (what, value) in &p.details {
                // The value takes what is left, and leaves room for its buttons.
                let value_text = widget::text::body(value.as_str()).width(Length::Fill).align_x(Alignment::End);
                let mut row: Vec<Element<_>> = vec![widget::text::body(kind(what)).into(), value_text.into()];
                if what == "email" {
                    row.push(button("mail-send-symbolic", fl!("write-email"), Message::Write(value.clone())));
                }
                row.push(button("edit-copy-symbolic", fl!("copy"), Message::Copy(value.clone())));
                section = section.add(settings::item_row(row));
            }
            col = col.push(section);
        }
        col.into()
    }

    fn editor<'a>(&'a self, form: &'a Form) -> Element<'a, Message> {
        let spacing = cosmic::theme::spacing();
        let name = widget::text_input(fl!("name-hint"), &form.name)
            .id(self.name_box.clone())
            .label(fl!("name"))
            .on_input(Message::Name)
            .on_submit(|_| Message::Save);
        let mut col = widget::column::with_capacity(form.fields.len() + 2).push(name).spacing(spacing.space_s);
        for (i, (what, value)) in form.fields.iter().enumerate() {
            let hint = if what == "birthday" { fl!("birthday-hint") } else { String::new() };
            let mut field = widget::text_input(hint, value)
                .label(kind(what))
                .on_input(move |v| Message::Field(i, v))
                .on_submit(|_| Message::Save);
            if self.wrong == Some(i) {
                // `error` alone only colours the box.
                field = field.error(self.error.as_str()).helper_text(self.error.as_str());
            }
            col = col.push(field);
        }
        col.push(
            widget::row::with_capacity(2)
                .push(widget::button::text(fl!("another-phone")).on_press(Message::More("mobile")))
                .push(widget::button::text(fl!("another-email")).on_press(Message::More("email")))
                .spacing(spacing.space_xs),
        )
        .into()
    }

    /// Above the form, and there however far it is scrolled.
    fn editor_title<'a>(&'a self, form: &'a Form) -> Element<'a, Message> {
        let spacing = cosmic::theme::spacing();
        let title = if form.id.is_some() { fl!("edit-contact") } else { fl!("new-contact") };
        let save = (!form.name.trim().is_empty()).then(|| self.free(Message::Save)).flatten();
        widget::row::with_capacity(3)
            .push(widget::text::title3(title).width(Length::Fill))
            .push(widget::button::standard(fl!("cancel")).on_press(Message::Cancel))
            .push(widget::button::suggested(fl!("save")).on_press_maybe(save))
            .spacing(spacing.space_xs)
            .align_y(Alignment::Center)
            .into()
    }
}

/// In the middle, however wide the window is.
fn wide<'a>(
    content: impl Into<Element<'a, Message>>,
) -> widget::Container<'a, Message, cosmic::Theme, cosmic::Renderer> {
    widget::container(content).center_x(Length::Fill)
}

fn button<'a>(icon: &'static str, tip: String, message: Message) -> Element<'a, Message> {
    widget::tooltip(
        widget::button::icon(widget::icon::from_name(icon)).on_press(message),
        widget::text::body(tip),
        widget::tooltip::Position::Bottom,
    )
    .into()
}

/// The first letters of a name in a circle, as phones show people.
fn avatar<'a>(name: &str) -> Element<'a, Message> {
    let letters = widget::text::title4(initials(name)).align_x(Alignment::Center);
    widget::container(letters)
        .center(Length::Fixed(48.0))
        .class(cosmic::theme::Container::custom(|theme| {
            let button = &theme.cosmic().button;
            cosmic::iced::widget::container::Style {
                text_color: Some(button.on.into()),
                background: Some(cosmic::iced::Color::from(button.base).into()),
                border: cosmic::iced::Border { radius: 24.0.into(), ..Default::default() },
                ..Default::default()
            }
        }))
        .into()
}

impl cosmic::Application for App {
    type Executor = executor::Default;
    type Flags = Flags;
    type Message = Message;
    const APP_ID: &'static str = "org.iliada.Contacts";

    fn core(&self) -> &Core {
        &self.core
    }
    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, flags: Flags) -> (Self, Task<Message>) {
        let mut app = App {
            core,
            nav: nav_bar::Model::default(),
            people: None,
            shown: None,
            awaited: None,
            wanted: None,
            query: String::new(),
            search: widget::Id::unique(),
            name_box: widget::Id::unique(),
            form: None,
            ask: None,
            error: String::new(),
            news: String::new(),
            wrong: None,
            busy: false,
            seen: changed("contacts"),
        };
        app.set_header_title(fl!("contacts"));
        let title = match app.core.main_window_id() {
            Some(id) => app.set_window_title(fl!("contacts"), id),
            None => Task::none(),
        };
        let load = app.started_for(&flags.file);
        (app, Task::batch([title, load]))
    }

    fn nav_model(&self) -> Option<&nav_bar::Model> {
        lists(self.people.as_ref().map(Vec::len), &self.query).then_some(&self.nav)
    }

    fn on_nav_select(&mut self, id: nav_bar::Id) -> Task<Message> {
        // What is being written is not lost by a click on the list.
        if let (None, Some(person)) = (&self.form, self.nav.data::<String>(id)) {
            self.shown = Some(person.clone());
            self.no_error();
            self.nav.activate(id);
        }
        Task::none()
    }

    fn header_start(&self) -> Vec<Element<'_, Message>> {
        let mut search = widget::search_input(fl!("search"), &self.query)
            .id(self.search.clone())
            .on_input(Message::Search)
            .width(Length::Fixed(240.0));
        if !self.query.is_empty() {
            search = search.on_clear(Message::EndSearch);
        }
        vec![search.into()]
    }

    fn header_end(&self) -> Vec<Element<'_, Message>> {
        let free = self.form.is_none() && !self.busy;
        let end = |icon: &'static str, tip: String, message: Message| {
            widget::tooltip(
                widget::button::icon(widget::icon::from_name(icon)).on_press_maybe(free.then_some(message)),
                widget::text::body(tip),
                widget::tooltip::Position::Bottom,
            )
        };
        vec![
            end("document-open-symbolic", fl!("import"), Message::Choose).into(),
            end("list-add-symbolic", fl!("new-contact"), Message::New).into(),
        ]
    }

    /// Started again: come forward, with the file it was started for.
    fn dbus_activation(&mut self, msg: dbus_activation::Message) -> Task<Message> {
        let load = match msg.msg {
            Details::ActivateAction { action, .. } => self.started_for(&action),
            _ => Task::none(),
        };
        let forward = match (self.core.main_window_id(), msg.activation_token) {
            (Some(id), Some(token)) => activation::activate(id, token),
            (Some(id), None) => cosmic::iced::window::gain_focus(id),
            (None, _) => Task::none(),
        };
        Task::batch([load, forward])
    }

    fn on_search(&mut self) -> Task<Message> {
        widget::text_input::focus(self.search.clone())
    }

    fn on_escape(&mut self) -> Task<Message> {
        if self.ask.take().is_some() {
            return Task::none();
        }
        self.update(if self.form.is_some() { Message::Cancel } else { Message::EndSearch })
    }

    fn subscription(&self) -> Subscription<Message> {
        cosmic::iced::time::every(Duration::from_secs(1)).map(|_| Message::Look)
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        let cancel = widget::button::standard(fl!("cancel")).on_press(Message::Cancel);
        Some(match self.ask.as_ref()? {
            Ask::Remove(p) => widget::dialog()
                .title(fl!("remove-title", name = p.name.clone()))
                .body(fl!("remove-desc"))
                .primary_action(widget::button::destructive(fl!("remove")).on_press(Message::Remove(p.id.clone())))
                .secondary_action(cancel)
                .into(),
            Ask::Import(file) => {
                let name = file.rsplit('/').next().unwrap_or(file).to_owned();
                widget::dialog()
                    .title(fl!("import-title", file = name))
                    .body(fl!("import-desc"))
                    .primary_action(
                        widget::button::suggested(fl!("import-yes")).on_press(Message::Import(file.clone())),
                    )
                    .secondary_action(cancel)
                    .into()
            }
        })
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Look => {
                let now = changed("contacts");
                if now != self.seen {
                    self.seen = now;
                    return self.load();
                }
            }
            // An answer to what is no longer in the search box is late.
            Message::Loaded(query, _) if query != self.query => {}
            Message::Loaded(_, Ok(people)) => {
                if let Some(name) = self.awaited.take()
                    && let Some(p) = people.iter().find(|p| p.name == name)
                {
                    self.shown = Some(p.id.clone());
                }
                if let Some(id) = self.wanted.take()
                    && self.form.is_none()
                    && people.iter().any(|p| p.id == id)
                {
                    self.shown = Some(id);
                }
                self.people = Some(people);
                self.list();
            }
            Message::Loaded(_, Err(e)) => {
                self.people.get_or_insert_default();
                self.error = trouble(&e);
            }
            Message::Search(query) => {
                self.query = query;
                return self.load();
            }
            Message::EndSearch => {
                if !self.query.is_empty() {
                    self.query.clear();
                    return self.load();
                }
            }
            Message::New => return self.open(Form::of(None)),
            Message::Edit => {
                if let Some(form) = self.person().map(|p| Form::of(Some(p))) {
                    return self.open(form);
                }
            }
            Message::Name(name) => {
                if let Some(form) = &mut self.form {
                    form.name = name;
                }
            }
            Message::Field(i, value) => {
                if let Some(field) = self.form.as_mut().and_then(|f| f.fields.get_mut(i)) {
                    field.1 = value;
                    if self.wrong == Some(i) {
                        self.no_error();
                    }
                }
            }
            Message::More(what) => {
                if let Some(form) = &mut self.form {
                    let at = form.more(what);
                    // The box the error is at may have moved down.
                    self.wrong = self.wrong.map(|i| if i >= at { i + 1 } else { i });
                }
            }
            Message::Save => {
                if let (Some(form), false) = (&self.form, self.busy) {
                    self.busy = true;
                    let (request, name) = (form.request(), form.name.clone());
                    return cosmic::task::future(async move {
                        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                        Message::Saved(control("contacts", request).await.map(|_| name))
                    });
                }
            }
            Message::Saved(result) => {
                self.busy = false;
                match result {
                    Ok(name) => {
                        // One who was there keeps the place, whatever the name.
                        let new = self.form.take().is_some_and(|f| f.id.is_none());
                        self.awaited = new.then_some(name);
                        self.no_error();
                        if new {
                            // Not hidden by a search for someone else.
                            self.query.clear();
                        }
                        return self.load();
                    }
                    Err(e) => {
                        self.wrong = self.form.as_ref().and_then(|f| f.wrong(&e));
                        self.error = trouble(&e);
                    }
                }
            }
            Message::CloseError => self.no_error(),
            Message::Cancel => {
                if self.ask.take().is_none() {
                    self.form = None;
                    self.no_error();
                }
            }
            Message::AskRemove => self.ask = self.person().cloned().map(Ask::Remove),
            Message::Remove(id) => {
                self.ask = None;
                self.busy = true;
                return cosmic::task::future(async move {
                    Message::Removed(control("contacts", vec!["remove-id".into(), id]).await)
                });
            }
            Message::Removed(result) => {
                self.busy = false;
                match result {
                    Ok(_) => self.shown = None,
                    Err(e) => self.error = trouble(&e),
                }
                return self.load();
            }
            Message::Copy(text) => return cosmic::iced::clipboard::write(text),
            Message::Write(to) => {
                return cosmic::task::future(async move {
                    let _ = tokio::process::Command::new("xdg-open").arg(format!("mailto:{to}")).status().await;
                    Message::Look
                });
            }
            Message::Choose => {
                self.busy = true;
                return cosmic::task::future(async {
                    let vcf = file_chooser::FileFilter::new(&fl!("contact-files")).glob("*.vcf").glob("*.VCF");
                    let chosen = file_chooser::open::Dialog::new().title(fl!("import")).filter(vcf).open_file().await;
                    let path = chosen.ok().and_then(|c| c.url().to_file_path().ok());
                    Message::Chosen(path.map(|p| p.to_string_lossy().into_owned()))
                });
            }
            Message::Chosen(file) => {
                self.busy = false;
                // Chosen by hand: that was the yes.
                if let Some(file) = file {
                    return self.update(Message::Import(file));
                }
            }
            Message::Import(file) => {
                self.ask = None;
                self.busy = true;
                return cosmic::task::future(async move {
                    Message::Imported(control("contacts", vec!["import".into(), file]).await)
                });
            }
            Message::Imported(result) => {
                self.busy = false;
                self.no_error();
                match result {
                    Ok(said) => self.news = fl!("contacts-brought", count = brought(&said)),
                    Err(e) => self.error = trouble(&e),
                }
                return self.load();
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let content = match (&self.form, self.person()) {
            (Some(form), _) => self.editor(form),
            (None, Some(p)) => self.card(p),
            (None, None) if self.error.is_empty() && self.news.is_empty() => return self.empty(),
            (None, None) => widget::text("").into(),
        };
        // Always the same parts, so an error does not take the keyboard away
        // from the box that is being written in.
        let mut top = widget::column::with_capacity(2).spacing(spacing.space_s).max_width(640.0);
        if let Some(form) = &self.form {
            top = top.push(self.editor_title(form));
        }
        let banner = !self.error.is_empty() && self.wrong.is_none();
        let above = if banner || !self.news.is_empty() || self.form.is_some() { spacing.space_s } else { 0 };
        if banner {
            top = top.push(widget::warning(self.error.as_str()).on_close(Message::CloseError));
        }
        if !self.news.is_empty() {
            top = top.push(widget::text::body(self.news.as_str()));
        }
        widget::column::with_capacity(2)
            .push(wide(top).padding([above, spacing.space_m, 0, spacing.space_m]))
            .push(
                widget::scrollable(wide(widget::container(content).max_width(640.0)).padding(spacing.space_m))
                    .height(Length::Fill),
            )
            .into()
    }
}
