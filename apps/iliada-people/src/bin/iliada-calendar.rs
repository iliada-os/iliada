//! Calendar: a month, and what is on the chosen day. What Homer adds shows
//! here at once, and the other way round.
//!
//!   iliada-calendar [file.ics]
//!
//! With a file, it asks whether to bring its events in.

use std::time::{Duration, SystemTime};

use chrono::{Datelike, Local, NaiveDate, Weekday};
use cosmic::app::{CosmicFlags, Settings, Task};
use cosmic::dbus_activation::{self, Details};
use cosmic::dialog::file_chooser;
use cosmic::iced::platform_specific::shell::commands::activation;
use cosmic::iced::{Alignment, Length, Limits, Size, Subscription};
use cosmic::widget::{self, settings};
use cosmic::{ApplicationExt, Core, Element, executor};
use iliada_notification_center::clock::Clock;
use iliada_people::calendar::{self, Busy, Form, On, SHOWN, Wrong};
use iliada_people::{changed, control, fl};

fn main() -> cosmic::iced::Result {
    let file = std::env::args().nth(1).unwrap_or_default();
    let asked = Some(file.as_str()).filter(|f| !f.is_empty());
    let Some(_only) = iliada_settings::one_window::claim(<App as cosmic::Application>::APP_ID, asked) else {
        return Ok(());
    };
    let least = Limits::NONE.min_width(680.0).min_height(460.0);
    let settings = Settings::default().size(Size::new(900.0, 600.0)).size_limits(least);
    cosmic::app::run_single_instance::<App>(settings, Flags { file })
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
    /// Look whether someone else changed the calendar, or a new day began.
    Look,
    /// What is on from this day.
    Loaded(NaiveDate, Result<Busy, String>),
    Day(NaiveDate),
    Month(i32),
    Today,
    New,
    Title(String),
    WholeDay(bool),
    From(String),
    To(String),
    Place(String),
    Repeat(usize),
    Save,
    Saved(Result<String, String>),
    Cancel,
    CloseNote,
    AskRemove(On),
    Remove(String),
    Removed(Result<String, String>),
    Choose,
    Chosen(Option<String>),
    Import(String),
    Imported(Result<String, String>),
}

enum Ask {
    Remove(On),
    Import(String),
}

struct App {
    core: Core,
    clock: Clock,
    week: Weekday,
    today: NaiveDate,
    /// The chosen day; its month is the one shown.
    day: NaiveDate,
    busy_days: Busy,
    title_box: widget::Id,
    from_box: widget::Id,
    to_box: widget::Id,
    repeats: Vec<String>,
    form: Option<Form>,
    wrong: Option<Wrong>,
    ask: Option<Ask>,
    /// What went wrong, and what was brought in.
    note: String,
    news: String,
    busy: bool,
    seen: Option<SystemTime>,
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn locale() -> String {
    let of = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
    of("LC_ALL").or_else(|| of("LC_TIME")).or_else(|| of("LANG")).unwrap_or_default()
}

impl App {
    fn load(&self) -> Task<Message> {
        let from = calendar::first_shown(self.day, self.week);
        cosmic::task::future(async move {
            let said = control("calendar", vec!["json-days".into(), from.to_string(), SHOWN.to_string()]).await;
            Message::Loaded(from, said.map(|json| calendar::read(&json)))
        })
    }

    fn go(&mut self, day: NaiveDate) -> Task<Message> {
        let same_month = (day.year(), day.month()) == (self.day.year(), self.day.month());
        self.day = day;
        self.news.clear();
        if let Some(form) = &mut self.form {
            // Choosing another day while writing: it is for that day.
            form.day = day;
        }
        if same_month { Task::none() } else { self.load() }
    }

    fn free(&self, message: Message) -> Option<Message> {
        (!self.busy).then_some(message)
    }

    fn trouble(&mut self, error: &str) {
        self.note = if error.contains("there are no events in") {
            fl!("no-events-in-file")
        } else if error.contains("not there any more") {
            fl!("event-gone")
        } else {
            fl!("trouble", error = error.trim_start_matches("Error: ").to_owned())
        };
    }

    fn month(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let title = widget::row::with_capacity(4)
            .push(widget::text::title4(calendar::month_name(self.day)).width(Length::Fill))
            .push(button("go-previous-symbolic", fl!("month-before"), Message::Month(-1)))
            .push(widget::button::text(fl!("today")).on_press(Message::Today))
            .push(button("go-next-symbolic", fl!("month-after"), Message::Month(1)))
            .align_y(Alignment::Center);
        let first = calendar::first_shown(self.day, self.week);
        let mut days = first.iter_days();
        let mut names = widget::row::with_capacity(7);
        for day in first.iter_days().take(7) {
            let name = widget::text::caption(calendar::weekday_name(day));
            names = names.push(name.width(Length::Fill).align_x(Alignment::Center));
        }
        let mut col = widget::column::with_capacity(8).push(title).push(names).spacing(spacing.space_xxs);
        for _ in 0..SHOWN / 7 {
            let mut week = widget::row::with_capacity(7).spacing(2);
            for day in days.by_ref().take(7) {
                week = week.push(self.one_day(day));
            }
            col = col.push(week);
        }
        col.width(Length::Fixed(340.0)).into()
    }

    fn one_day(&self, day: NaiveDate) -> Element<'_, Message> {
        let class = match () {
            () if day == self.day => cosmic::theme::Button::Suggested,
            () if day == self.today => cosmic::theme::Button::Standard,
            () => cosmic::theme::Button::Text,
        };
        let number = widget::text::body(day.day().to_string()).align_x(Alignment::Center);
        let number = if day.month() == self.day.month() {
            number
        } else {
            let mut faint: cosmic::iced::Color = cosmic::theme::active().cosmic().on_bg_color().into();
            faint.a = 0.5;
            number.class(cosmic::theme::Text::Color(faint))
        };
        // A dot under a day that has something on.
        let dot = widget::text(if self.busy_days.contains_key(&day) { "•" } else { " " })
            .size(18)
            .line_height(cosmic::iced::widget::text::LineHeight::Absolute(8.0.into()));
        let inside = widget::column::with_capacity(2).push(number).push(dot).align_x(Alignment::Center);
        widget::button::custom(widget::container(inside).center(Length::Fill))
            .class(class)
            .padding(0)
            .width(Length::Fill)
            .height(Length::Fixed(44.0))
            .on_press(Message::Day(day))
            .into()
    }

    fn agenda(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let mut col = widget::column::with_capacity(2)
            .push(widget::text::title4(calendar::day_name(self.day, self.today)))
            .spacing(spacing.space_s);
        let Some(on) = self.busy_days.get(&self.day) else {
            return col
                .push(widget::text::body(fl!("nothing-on")))
                .push(widget::button::standard(fl!("new-event")).on_press(Message::New))
                .into();
        };
        let mut section = settings::section();
        for one in on {
            let mut what = widget::column::with_capacity(3)
                .push(widget::text::body(one.title.as_str()))
                .push(widget::text::caption(calendar::when(one, self.clock)))
                .width(Length::Fill);
            if !one.place.is_empty() {
                what = what.push(widget::text::caption(one.place.as_str()));
            }
            let mut row: Vec<Element<_>> = vec![what.into()];
            if one.repeats {
                row.push(hint("view-refresh-symbolic", fl!("repeats")));
            }
            row.push(button("edit-delete-symbolic", fl!("remove"), Message::AskRemove(one.clone())));
            section = section.add(settings::item_row(row));
        }
        col = col.push(section);
        col.into()
    }

    fn editor<'a>(&'a self, form: &'a Form) -> Element<'a, Message> {
        let spacing = cosmic::theme::spacing();
        let input =
            |hint: String, value: &'a str, label: String, wrong: Option<(Wrong, String)>, on: fn(String) -> Message| {
                let field = widget::text_input(hint, value).label(label).on_input(on).on_submit(|_| Message::Save);
                match wrong {
                    Some((w, why)) if self.wrong == Some(w) => field.error(why.clone()).helper_text(why),
                    _ => field,
                }
            };
        let title =
            input(String::new(), &form.title, fl!("title"), Some((Wrong::Title, fl!("needs-title"))), Message::Title);
        let mut col = widget::column::with_capacity(5)
            .push(title.id(self.title_box.clone()))
            .push(settings::item(fl!("all-day"), widget::toggler(form.whole_day).on_toggle(Message::WholeDay)))
            .spacing(spacing.space_s);
        if !form.whole_day {
            let bad = |w: Wrong| Some((w, fl!("bad-hour")));
            let like = |h: u32| {
                let at = chrono::NaiveTime::from_hms_opt(h, 0, 0);
                calendar::when(&On { from: at, to: at, ..On::default() }, self.clock)
            };
            col = col.push(
                widget::row::with_capacity(2)
                    .push(
                        input(like(14), &form.from, fl!("starts"), bad(Wrong::From), Message::From)
                            .id(self.from_box.clone()),
                    )
                    .push(input(like(15), &form.to, fl!("ends"), bad(Wrong::To), Message::To).id(self.to_box.clone()))
                    .spacing(spacing.space_s),
            );
        }
        col.push(input(String::new(), &form.place, fl!("place"), None, Message::Place))
            .push(settings::item(fl!("repeat"), widget::dropdown(&self.repeats, Some(form.repeat), Message::Repeat)))
            .into()
    }

    /// Above the form, and there however far it is scrolled.
    fn editor_title(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        widget::row::with_capacity(3)
            .push(
                widget::column::with_capacity(2)
                    .push(widget::text::title4(fl!("new-event")))
                    .push(widget::text::body(calendar::day_name(self.day, self.today)))
                    .width(Length::Fill),
            )
            .push(widget::button::standard(fl!("cancel")).on_press(Message::Cancel))
            .push(widget::button::suggested(fl!("save")).on_press_maybe(self.free(Message::Save)))
            .spacing(spacing.space_xs)
            .align_y(Alignment::Center)
            .into()
    }
}

fn hint<'a>(icon: &'static str, tip: String) -> Element<'a, Message> {
    widget::tooltip(
        widget::icon::from_name(icon).size(16).icon(),
        widget::text::body(tip),
        widget::tooltip::Position::Bottom,
    )
    .into()
}

fn button<'a>(icon: &'static str, tip: String, message: Message) -> Element<'a, Message> {
    widget::tooltip(
        widget::button::icon(widget::icon::from_name(icon)).on_press(message),
        widget::text::body(tip),
        widget::tooltip::Position::Bottom,
    )
    .into()
}

impl cosmic::Application for App {
    type Executor = executor::Default;
    type Flags = Flags;
    type Message = Message;
    const APP_ID: &'static str = "org.iliada.Calendar";

    fn core(&self) -> &Core {
        &self.core
    }
    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, flags: Flags) -> (Self, Task<Message>) {
        let mut app = App {
            core,
            clock: Clock::load(),
            week: calendar::week_starts(&locale()),
            today: today(),
            day: today(),
            busy_days: Busy::new(),
            title_box: widget::Id::unique(),
            from_box: widget::Id::unique(),
            to_box: widget::Id::unique(),
            repeats: calendar::repeats(),
            form: None,
            wrong: None,
            ask: Some(flags.file).filter(|f| !f.is_empty()).map(Ask::Import),
            note: String::new(),
            news: String::new(),
            busy: false,
            seen: changed("calendar"),
        };
        app.set_header_title(fl!("calendar"));
        let title = match app.core.main_window_id() {
            Some(id) => app.set_window_title(fl!("calendar"), id),
            None => Task::none(),
        };
        let load = app.load();
        (app, Task::batch([title, load]))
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
            end("document-open-symbolic", fl!("import-events"), Message::Choose).into(),
            end("list-add-symbolic", fl!("new-event"), Message::New).into(),
        ]
    }

    /// Started again: come forward, with the file it was started for.
    fn dbus_activation(&mut self, msg: dbus_activation::Message) -> Task<Message> {
        if let Details::ActivateAction { action, .. } = msg.msg {
            self.ask = Some(Ask::Import(action));
        }
        match (self.core.main_window_id(), msg.activation_token) {
            (Some(id), Some(token)) => activation::activate(id, token),
            (Some(id), None) => cosmic::iced::window::gain_focus(id),
            (None, _) => Task::none(),
        }
    }

    fn on_escape(&mut self) -> Task<Message> {
        self.update(Message::Cancel)
    }

    fn subscription(&self) -> Subscription<Message> {
        cosmic::iced::time::every(Duration::from_secs(1)).map(|_| Message::Look)
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        let cancel = widget::button::standard(fl!("cancel")).on_press(Message::Cancel);
        Some(match self.ask.as_ref()? {
            Ask::Remove(on) => widget::dialog()
                .title(fl!("remove-title", name = on.title.clone()))
                .body(if on.repeats { fl!("remove-every-time") } else { fl!("remove-event-desc") })
                .primary_action(widget::button::destructive(fl!("remove")).on_press(Message::Remove(on.id.clone())))
                .secondary_action(cancel)
                .into(),
            Ask::Import(file) => {
                let name = file.rsplit('/').next().unwrap_or(file).to_owned();
                widget::dialog()
                    .title(fl!("import-events-title", file = name))
                    .body(fl!("import-events-desc"))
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
                let now = today();
                if now != self.today {
                    // Midnight: who was looking at today still is.
                    let follow = self.day == self.today && self.form.is_none();
                    self.today = now;
                    if follow {
                        return self.go(now);
                    }
                }
                let changed = changed("calendar");
                if changed != self.seen {
                    self.seen = changed;
                    return self.load();
                }
            }
            // An answer about a month that is no longer shown is late.
            Message::Loaded(from, _) if from != calendar::first_shown(self.day, self.week) => {}
            Message::Loaded(_, Ok(busy)) => self.busy_days = busy,
            Message::Loaded(_, Err(e)) => self.trouble(&e),
            Message::Day(day) => return self.go(day),
            Message::Month(n) => return self.go(calendar::months_away(self.day, n)),
            Message::Today => return self.go(self.today),
            Message::New => {
                self.note.clear();
                self.news.clear();
                self.wrong = None;
                self.form = Some(Form { day: self.day, ..Form::default() });
                return widget::text_input::focus(self.title_box.clone());
            }
            Message::Title(text) => self.write(Wrong::Title, |f| f.title = text),
            Message::From(text) => self.write(Wrong::From, |f| f.from = text),
            Message::To(text) => self.write(Wrong::To, |f| f.to = text),
            Message::Place(text) => {
                if let Some(form) = &mut self.form {
                    form.place = text;
                }
            }
            Message::WholeDay(on) => {
                if let Some(form) = &mut self.form {
                    form.whole_day = on;
                }
            }
            Message::Repeat(i) => {
                if let Some(form) = &mut self.form {
                    form.repeat = i;
                }
            }
            Message::Save => {
                if let (Some(form), false) = (&self.form, self.busy) {
                    match form.request() {
                        Err(wrong) => {
                            self.wrong = Some(wrong);
                            let field = match wrong {
                                Wrong::Title => &self.title_box,
                                Wrong::From => &self.from_box,
                                Wrong::To => &self.to_box,
                            };
                            return widget::text_input::focus(field.clone());
                        }
                        Ok(request) => {
                            self.wrong = None;
                            self.busy = true;
                            return cosmic::task::future(
                                async move { Message::Saved(control("calendar", request).await) },
                            );
                        }
                    }
                }
            }
            Message::Saved(result) => {
                self.busy = false;
                match result {
                    Ok(_) => {
                        self.form = None;
                        self.note.clear();
                        return self.load();
                    }
                    Err(e) => self.trouble(&e),
                }
            }
            Message::CloseNote => self.note.clear(),
            Message::Cancel => {
                if self.ask.take().is_none() {
                    self.form = None;
                    self.wrong = None;
                    self.note.clear();
                }
            }
            Message::AskRemove(on) => self.ask = Some(Ask::Remove(on)),
            Message::Remove(id) => {
                self.ask = None;
                self.busy = true;
                return cosmic::task::future(async move {
                    Message::Removed(control("calendar", vec!["remove-id".into(), id]).await)
                });
            }
            Message::Removed(result) => {
                self.busy = false;
                if let Err(e) = result {
                    self.trouble(&e);
                }
                return self.load();
            }
            Message::Choose => {
                self.busy = true;
                return cosmic::task::future(async {
                    let ics = file_chooser::FileFilter::new(&fl!("calendar-files")).glob("*.ics").glob("*.ICS");
                    let ask = file_chooser::open::Dialog::new().title(fl!("import-events")).filter(ics);
                    let path = ask.open_file().await.ok().and_then(|c| c.url().to_file_path().ok());
                    Message::Chosen(path.map(|p| p.to_string_lossy().into_owned()))
                });
            }
            Message::Chosen(file) => {
                self.note.clear();
                self.news.clear();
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
                    Message::Imported(control("calendar", vec!["import".into(), file]).await)
                });
            }
            Message::Imported(result) => {
                self.busy = false;
                match result {
                    // They may all be in another month.
                    Ok(said) => {
                        let count = calendar::brought(&said);
                        self.news = fl!("brought", count = count);
                    }
                    Err(e) => self.trouble(&e),
                }
                return self.load();
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let mut top = widget::column::with_capacity(2).spacing(spacing.space_s);
        if self.form.is_some() {
            top = top.push(self.editor_title());
        }
        if !self.note.is_empty() {
            top = top.push(widget::warning(self.note.as_str()).on_close(Message::CloseNote));
        }
        if !self.news.is_empty() {
            top = top.push(widget::text::body(self.news.as_str()));
        }
        let side = self.form.as_ref().map_or_else(|| self.agenda(), |form| self.editor(form));
        // The same parts with and without a note, so the box that is being
        // written in keeps the keyboard.
        let side = widget::column::with_capacity(2)
            .push(top)
            .push(widget::scrollable(widget::container(side).padding([0, spacing.space_s, 0, 0])).height(Length::Fill))
            .spacing(if self.form.is_some() || !self.note.is_empty() || !self.news.is_empty() {
                spacing.space_s
            } else {
                0
            })
            .width(Length::Fill);
        widget::row::with_capacity(2)
            .push(widget::scrollable(self.month()))
            .push(side)
            .spacing(spacing.space_l)
            .padding(spacing.space_m)
            .into()
    }
}

impl App {
    /// Write in one box of the form; what was wrong with it is over.
    fn write(&mut self, what: Wrong, write: impl FnOnce(&mut Form)) {
        if let Some(form) = &mut self.form {
            write(form);
        }
        if self.wrong == Some(what) {
            self.wrong = None;
        }
    }
}
