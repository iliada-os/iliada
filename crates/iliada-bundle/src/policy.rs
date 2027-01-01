//! What every app may use, in one file people and agents can read (ADR 0007).
//!
//! Two files, one format:
//!
//! * `~/.config/iliada/permissions.toml`: **this person's** answers, one
//!   table per app, with every capability spelled out and a generated risk
//!   summary. Iliada writes it (first-launch prompts, Settings → Privacy,
//!   `iliada permissions set`, Homer after you confirm) and reads it before
//!   every launch. You may edit it by hand; edits apply the next time the app
//!   opens.
//! * `/etc/iliada/permissions.toml`: the **computer's** limits, set by an
//!   administrator through the system service (git-backed, backed up,
//!   undoable). It can only take access away (`deny`, or `read-only` for a
//!   folder), for every person and for one app or all of them (`[all]`).
//!
//! What an app gets is the narrowest of: what it declares (`Permissions.toml`),
//! the computer's limits, and the person's answer. A file Iliada cannot
//! read never widens anything: a syntax error makes every decided
//! capability `deny` until it is fixed, and a bad value denies that one
//! capability. The file only says what is enforced: what Iliada cannot
//! restrict yet is written `unrestricted`, and what sandboxes never get is
//! written `deny` and cannot be changed.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use iliada_types::lang::{self, either, in_greek};
use iliada_types::{Capability, ClipboardAccess, FileScope, KnownDir, say};
use serde::{Serialize, Serializer};

use crate::{Bundle, IsolationTier};

/// The machine-readable schema `iliada permissions --json` follows
/// (docs/permissions-schema.md). Bumped only on incompatible changes.
pub const SCHEMA: &str = "iliada.permissions/1";
/// `version = 1` at the top of both files.
pub const FORMAT_VERSION: i64 = 1;
/// The computer's limits.
pub const SYSTEM_PATH: &str = "/etc/iliada/permissions.toml";

// ---------------------------------------------------------------------------
// Capabilities

/// One thing an app could use or do. Names are stable (they are the file's
/// keys and the JSON schema's).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    Network,
    Folder(KnownDir),
    /// `~/Projects` and this computer's programs, for apps that write code.
    Developer,
    Camera,
    Microphone,
    Sound,
    ScreenCapture,
    ClipboardRead,
    ClipboardWrite,
    Background,
    Notifications,
    Location,
    Autostart,
    Usb,
    Bluetooth,
    SystemChanges,
    OtherApps,
    /// Homer may read this app's windows and act in them.
    ControlledByHomer,
}

/// How Iliada handles a capability today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Apps that declare it get it only as the person decides; enforced by
    /// the sandbox. `default` applies until they answer.
    Decided { default: Value },
    /// Sandboxed apps are never given a way to do this (enforced).
    Never { why: &'static str },
    /// Iliada cannot restrict this yet: every sandboxed app can do it.
    NotRestrictedYet { why: &'static str },
}

impl Key {
    pub const ALL: [Key; 22] = [
        Key::Network,
        Key::Folder(KnownDir::Documents),
        Key::Folder(KnownDir::Downloads),
        Key::Folder(KnownDir::Music),
        Key::Folder(KnownDir::Pictures),
        Key::Folder(KnownDir::Videos),
        Key::Developer,
        Key::Camera,
        Key::Microphone,
        Key::Sound,
        Key::ScreenCapture,
        Key::ClipboardRead,
        Key::ClipboardWrite,
        Key::Background,
        Key::Notifications,
        Key::Location,
        Key::Autostart,
        Key::Usb,
        Key::Bluetooth,
        Key::SystemChanges,
        Key::OtherApps,
        Key::ControlledByHomer,
    ];

    /// The key in the file and in JSON.
    pub fn name(self) -> &'static str {
        match self {
            Key::Network => "network",
            Key::Folder(KnownDir::Documents) => "files.documents",
            Key::Folder(KnownDir::Downloads) => "files.downloads",
            Key::Folder(KnownDir::Music) => "files.music",
            Key::Folder(KnownDir::Pictures) => "files.pictures",
            Key::Folder(KnownDir::Videos) => "files.videos",
            Key::Developer => "developer",
            Key::Camera => "camera",
            Key::Microphone => "microphone",
            Key::Sound => "sound",
            Key::ScreenCapture => "screen_capture",
            Key::ClipboardRead => "clipboard.read",
            Key::ClipboardWrite => "clipboard.write",
            Key::Background => "background",
            Key::Notifications => "notifications",
            Key::Location => "location",
            Key::Autostart => "autostart",
            Key::Usb => "devices.usb",
            Key::Bluetooth => "devices.bluetooth",
            Key::SystemChanges => "system_changes",
            Key::OtherApps => "other_apps",
            Key::ControlledByHomer => "controlled_by_homer",
        }
    }

    pub fn parse(s: &str) -> Option<Key> {
        Key::ALL.into_iter().find(|k| k.name() == s)
    }

    /// How people read it ("Pictures folder", "Internet").
    /// The label inside a sentence ("the camera", "Bluetooth", "USB devices").
    pub fn phrase(self) -> String {
        let l = self.label();
        if in_greek() {
            // "Συσκευές USB" in the middle of a sentence: only the first letter.
            let mut rest = l.chars();
            let first = rest.next().into_iter().flat_map(char::to_lowercase);
            if matches!(self, Key::ControlledByHomer | Key::Bluetooth) { l } else { first.chain(rest).collect() }
        } else if matches!(self, Key::Usb | Key::Bluetooth | Key::Folder(_) | Key::Developer | Key::ControlledByHomer) {
            l
        } else {
            l.to_lowercase()
        }
    }

    pub fn label(self) -> String {
        let (en, el) = match self {
            Key::Folder(d) => return say!("{} folder", "Φάκελος «{}»", d.shown()),
            Key::Network => ("Internet", "Διαδίκτυο"),
            Key::Developer => ("Projects folder and developer tools", "Φάκελος Projects και εργαλεία προγραμματισμού"),
            Key::Camera => ("Camera", "Κάμερα"),
            Key::Microphone => ("Microphone", "Μικρόφωνο"),
            Key::Sound => ("Sound", "Ήχος"),
            Key::ScreenCapture => ("Screen recording", "Εγγραφή οθόνης"),
            Key::ClipboardRead => ("Reading the clipboard", "Ανάγνωση του προχείρου"),
            Key::ClipboardWrite => ("Changing the clipboard", "Αλλαγή του προχείρου"),
            Key::Background => ("Running in the background", "Εκτέλεση στο παρασκήνιο"),
            Key::Notifications => ("Notifications", "Ειδοποιήσεις"),
            Key::Location => ("Location", "Τοποθεσία"),
            Key::Autostart => ("Starting at login", "Εκκίνηση με τη σύνδεση"),
            Key::Usb => ("USB devices", "Συσκευές USB"),
            Key::Bluetooth => ("Bluetooth", "Bluetooth"),
            Key::SystemChanges => ("Changing the system", "Αλλαγές στο σύστημα"),
            Key::OtherApps => ("Talking to other apps", "Επικοινωνία με άλλες εφαρμογές"),
            Key::ControlledByHomer => ("Homer may control", "Ο Όμηρος μπορεί να τη χειρίζεται"),
        };
        either(en, el).into()
    }

    /// Decided for every app, even if the app does not declare it: this is
    /// about what Homer may do, not what the app asks for.
    pub fn always_decided(self) -> bool {
        matches!(self, Key::ControlledByHomer)
    }

    /// The capability an app declares for this key, when there is one.
    pub fn from_capability(c: &Capability) -> Option<Key> {
        Some(match c {
            Capability::Camera => Key::Camera,
            Capability::Microphone => Key::Microphone,
            Capability::Sound => Key::Sound,
            Capability::Developer => Key::Developer,
            Capability::Files(FileScope::KnownDir(d)) => Key::Folder(*d),
            Capability::Files(FileScope::UserPicked) => return None,
            Capability::ScreenCapture => Key::ScreenCapture,
            Capability::Clipboard(ClipboardAccess::Read) => Key::ClipboardRead,
            Capability::Clipboard(ClipboardAccess::Write) => Key::ClipboardWrite,
            Capability::Notifications => Key::Notifications,
            Capability::Location(_) => Key::Location,
        })
    }

    pub fn folder(self) -> Option<KnownDir> {
        match self {
            Key::Folder(d) => Some(d),
            _ => None,
        }
    }

    /// What Iliada can enforce for this key today. Keep this table honest:
    /// it is what the file, Settings, agora and Homer all say.
    pub fn rule(self) -> Rule {
        match self {
            Key::Network | Key::Sound => Rule::Decided { default: Value::Allow },
            Key::Folder(_) | Key::Developer | Key::Camera | Key::Microphone => Rule::Decided { default: Value::Ask },
            Key::ScreenCapture => Rule::NotRestrictedYet {
                why: either(
                    "the desktop does not yet tell sandboxed windows apart, so any app with a window could capture the screen",
                    "η επιφάνεια εργασίας δεν ξεχωρίζει ακόμη τα απομονωμένα παράθυρα, οπότε κάθε εφαρμογή με παράθυρο θα μπορούσε να καταγράψει την οθόνη",
                ),
            },
            Key::ClipboardRead => Rule::NotRestrictedYet {
                why: either(
                    "the desktop gives every window the clipboard, so any app with a window could read what you copy",
                    "η επιφάνεια εργασίας δίνει το πρόχειρο σε κάθε παράθυρο, οπότε κάθε εφαρμογή με παράθυρο θα μπορούσε να διαβάσει ό,τι αντιγράφετε",
                ),
            },
            Key::ClipboardWrite => Rule::NotRestrictedYet {
                why: either(
                    "the desktop gives every window the clipboard, so any app with a window could replace what you copied",
                    "η επιφάνεια εργασίας δίνει το πρόχειρο σε κάθε παράθυρο, οπότε κάθε εφαρμογή με παράθυρο θα μπορούσε να αντικαταστήσει ό,τι αντιγράψατε",
                ),
            },
            Key::Background => Rule::NotRestrictedYet {
                why: either(
                    "an app keeps running, even with no window open, until you quit it or log out",
                    "μια εφαρμογή συνεχίζει να τρέχει, ακόμη και χωρίς ανοιχτό παράθυρο, μέχρι να την κλείσετε ή να αποσυνδεθείτε",
                ),
            },
            Key::Notifications => Rule::Never {
                why: either(
                    "there is no notification service inside the sandbox (no D-Bus)",
                    "δεν υπάρχει υπηρεσία ειδοποιήσεων μέσα στην απομόνωση (ούτε D-Bus)",
                ),
            },
            Key::Location => Rule::Never {
                why: either(
                    "there is no location service inside the sandbox",
                    "δεν υπάρχει υπηρεσία τοποθεσίας μέσα στην απομόνωση",
                ),
            },
            Key::Autostart => Rule::Never {
                why: either(
                    "apps cannot see your startup folder or the system's services",
                    "οι εφαρμογές δεν βλέπουν τον φάκελο εκκίνησης ή τις υπηρεσίες του συστήματος",
                ),
            },
            Key::Usb => Rule::Never {
                why: either(
                    "no USB devices are put in the sandbox",
                    "καμία συσκευή USB δεν φτάνει μέσα στην απομόνωση",
                ),
            },
            Key::Bluetooth => Rule::Never {
                why: either(
                    "there is no Bluetooth service inside the sandbox",
                    "δεν υπάρχει υπηρεσία Bluetooth μέσα στην απομόνωση",
                ),
            },
            Key::SystemChanges => Rule::Never {
                why: either(
                    "the system service's socket is not in the sandbox",
                    "η υπηρεσία του συστήματος δεν είναι προσβάσιμη μέσα από την απομόνωση",
                ),
            },
            Key::OtherApps => Rule::Never {
                why: either(
                    "each app has its own processes and memory, and no D-Bus session bus",
                    "κάθε εφαρμογή έχει τις δικές της διεργασίες και μνήμη, χωρίς κοινό δίαυλο D-Bus",
                ),
            },
            Key::ControlledByHomer => Rule::Decided { default: Value::Ask },
        }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl Serialize for Key {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

/// A value in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Value {
    /// Allowed.
    Allow,
    /// Not allowed.
    Deny,
    /// Not decided: asked the next time the app opens (no access until then).
    Ask,
    /// A folder the app may read but not change.
    ReadOnly,
    /// A folder the app may read, change and delete files in.
    ReadWrite,
    /// The app does not declare it, so it never gets it.
    NotRequested,
    /// Iliada cannot restrict it yet.
    Unrestricted,
}

impl Value {
    pub fn name(self) -> &'static str {
        match self {
            Value::Allow => "allow",
            Value::Deny => "deny",
            Value::Ask => "ask",
            Value::ReadOnly => "read-only",
            Value::ReadWrite => "read-write",
            Value::NotRequested => "not-requested",
            Value::Unrestricted => "unrestricted",
        }
    }

    pub fn parse(s: &str) -> Option<Value> {
        [
            Value::Allow,
            Value::Deny,
            Value::Ask,
            Value::ReadOnly,
            Value::ReadWrite,
            Value::NotRequested,
            Value::Unrestricted,
        ]
        .into_iter()
        .find(|v| v.name() == s)
    }

    /// The app can use it now.
    pub fn grants(self) -> bool {
        matches!(self, Value::Allow | Value::ReadOnly | Value::ReadWrite | Value::Unrestricted)
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

/// The values a person may write for `key`.
pub fn choices(key: Key) -> &'static [Value] {
    match (key.rule(), key.folder()) {
        (Rule::Decided { .. }, Some(_)) => &[Value::ReadWrite, Value::ReadOnly, Value::Deny, Value::Ask],
        (Rule::Decided { .. }, None) => &[Value::Allow, Value::Deny, Value::Ask],
        (Rule::Never { .. }, _) => &[Value::Deny],
        (Rule::NotRestrictedYet { .. }, _) => &[Value::Unrestricted],
    }
}

/// Words people type for a value ("on", "yes", "rw").
pub fn parse_choice(key: Key, s: &str) -> Option<Value> {
    let s = s.trim().to_lowercase();
    let v = match s.as_str() {
        "allow" | "on" | "yes" | "true" | "allowed" => {
            if key.folder().is_some() {
                Value::ReadWrite
            } else {
                Value::Allow
            }
        }
        "deny" | "off" | "no" | "false" | "denied" | "none" => Value::Deny,
        "rw" | "readwrite" | "read_write" => Value::ReadWrite,
        "ro" | "readonly" | "read_only" | "read" => Value::ReadOnly,
        other => Value::parse(other)?,
    };
    Some(v)
}

// ---------------------------------------------------------------------------
// Apps

/// Before a browser's id: Homer in the person's own browsing there.
pub const OWN_BROWSING: &str = "browser:";

/// Where an app comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    /// A sandboxed `.app` from agora (or built from Debian's package through agora).
    Agora,
    /// Part of Iliada or the desktop; runs as you, outside any sandbox.
    BuiltIn,
    /// A command-line tool from Settings → Tools; runs as you, outside any sandbox.
    Package,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Agora => "agora",
            Source::BuiltIn => "built-in",
            Source::Package => "package",
        }
    }

    pub fn sandboxed(self) -> bool {
        self == Source::Agora
    }
}

/// What Iliada knows about an app, from its validated bundle (never from the app).
#[derive(Debug, Clone, PartialEq)]
pub struct AppFacts {
    pub id: String,
    pub name: String,
    pub source: Source,
    /// How it is isolated (sandboxed apps only).
    pub isolation: Option<IsolationTier>,
    /// What it declares, with the purpose it gives.
    pub declared: BTreeMap<Key, String>,
    /// It adds results to Search under a keyword (ADR 0009).
    pub search: Option<crate::search::Extension>,
}

impl AppFacts {
    /// An installed bundle, isolated as `isolation` (its own setting, or the
    /// person's Extra isolation, or High security mode).
    pub fn from_bundle(b: &Bundle, isolation: IsolationTier) -> Self {
        let mut declared = BTreeMap::new();
        if b.info.network {
            declared.insert(Key::Network, "Uses the internet (shown in agora before installing).".to_owned());
        }
        for r in &b.permissions.requests {
            if let Some(k) = Key::from_capability(&r.capability) {
                declared.entry(k).or_insert_with(|| r.shown_purpose().to_owned());
            }
        }
        Self {
            id: b.info.id.as_str().to_owned(),
            name: b.info.name.clone(),
            source: Source::Agora,
            isolation: Some(isolation),
            declared,
            search: None,
        }
    }

    /// An app as agora describes it before installing.
    pub fn from_declared(id: &str, name: &str, network: bool, caps: &[Capability]) -> Self {
        let mut declared = BTreeMap::new();
        if network {
            declared.insert(Key::Network, String::new());
        }
        for c in caps {
            if let Some(k) = Key::from_capability(c) {
                declared.insert(k, String::new());
            }
        }
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            source: Source::Agora,
            isolation: Some(IsolationTier::Namespace),
            declared,
            search: None,
        }
    }

    /// An app as agora's catalog lists it: `network`, and what it may ask
    /// for by the permissions file's names (unknown names grant nothing).
    pub fn from_catalog<'a>(id: &str, name: &str, network: bool, keys: impl IntoIterator<Item = &'a str>) -> Self {
        let mut f = Self::from_declared(id, name, network, &[]);
        for k in keys.into_iter().filter_map(Key::parse) {
            f.declared.insert(k, String::new());
        }
        f
    }

    pub fn unsandboxed(id: &str, name: &str, source: Source) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            source,
            isolation: None,
            declared: BTreeMap::new(),
            search: None,
        }
    }

    /// The person's own browsing in this app, signed in, which Homer may use
    /// apart from the app itself (ADR 0011). For the browsers that can have
    /// his extension.
    pub fn own_browsing(&self) -> Option<Self> {
        let id = self.id.to_lowercase();
        (self.source.sandboxed() && (id.contains("google-chrome") || id.contains("chromium")))
            .then(|| Self::unsandboxed(&format!("{OWN_BROWSING}{}", self.id), &self.name, Source::BuiltIn))
    }

    pub fn declares(&self, key: Key) -> bool {
        self.declared.contains_key(&key)
    }
}

// ---------------------------------------------------------------------------
// Reading the files

/// Something wrong in a permissions file, said plainly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file)?;
        match (&self.app, &self.key) {
            (Some(a), Some(k)) => write!(f, ", {a}, {k}")?,
            (Some(a), None) => write!(f, ", {a}")?,
            (None, Some(k)) => write!(f, ", {k}")?,
            (None, None) => {}
        }
        write!(f, ": {}", self.message)
    }
}

/// The `[homer]` table: the global switch, the whole-screen grant, and
/// reading notifications.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HomerSection {
    /// `None`: not written. Defaults to on for a person, and not off for
    /// the computer.
    pub control: Option<bool>,
    /// Screenshots and the virtual mouse and keyboard. `None`: ask.
    pub screen: Option<Value>,
    /// Reading the person's notifications (the Notification Center's
    /// history). `None`: ask.
    pub notifications: Option<Value>,
}

/// One file, read. `broken`: Iliada could not read it at all, so every
/// decided capability is denied until it is fixed.
#[derive(Debug, Clone, Default)]
pub struct Loaded {
    pub exists: bool,
    pub broken: bool,
    pub problems: Vec<Problem>,
    /// app id (`*` for `[all]` in the system file) → key → value.
    pub apps: BTreeMap<String, BTreeMap<Key, Value>>,
    /// Values that were not understood (and so are `deny`).
    pub invalid: BTreeSet<(String, Key)>,
    pub homer: HomerSection,
}

/// Keys Iliada writes for people to read; never decisions.
const INFORMATIONAL: [&str; 9] =
    ["name", "source", "isolation", "risk", "worst_case", "summary", "installed", "all", "search_extension"];

/// Which file a [`parse`] reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// A person's answers.
    User,
    /// The computer's limits: only `deny`, or `read-only` for a folder.
    System,
}

fn shown_choices(key: Key) -> String {
    choices(key).iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(", ")
}

/// Read a permissions file's text. Never fails: problems are listed, and
/// anything not understood grants nothing.
pub fn parse(text: &str, file: &str, layer: Layer) -> Loaded {
    let mut out = Loaded { exists: true, ..Loaded::default() };
    let problem = |app: Option<&str>, key: Option<&str>, message: String| Problem {
        file: file.to_owned(),
        app: app.map(str::to_owned),
        key: key.map(str::to_owned),
        message,
    };
    let table: toml::Table = match text.parse() {
        Ok(t) => t,
        Err(e) => {
            out.broken = true;
            let msg = e.to_string().lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
            out.problems.push(problem(
                None,
                None,
                say!(
                    "cannot be read ({msg}); every app is denied until it is fixed",
                    "δεν διαβάζεται ({msg})· καμία εφαρμογή δεν παίρνει άδεια μέχρι να διορθωθεί"
                ),
            ));
            return out;
        }
    };
    match table.get("version") {
        None => {}
        Some(toml::Value::Integer(v)) if *v <= FORMAT_VERSION => {}
        Some(v) => {
            out.broken = true;
            out.problems.push(problem(
                None,
                Some("version"),
                say!("{v} is not a version this Iliada knows (it knows {FORMAT_VERSION}); every app is denied", "η έκδοση {v} δεν είναι γνωστή σε αυτή την Ιλιάδα (γνωρίζει την {FORMAT_VERSION})· καμία εφαρμογή δεν παίρνει άδεια"),
            ));
            return out;
        }
    }
    for (k, v) in &table {
        match (k.as_str(), v) {
            ("version", _) => {}
            ("apps", toml::Value::Table(apps)) => {
                for (id, entry) in apps {
                    let toml::Value::Table(entry) = entry else {
                        out.broken = true;
                        out.problems.push(problem(
                            Some(id),
                            None,
                            either("must be a table ([apps.\"id\"]); every app is denied until it is fixed", "πρέπει να είναι πίνακας ([apps.\"id\"])· καμία εφαρμογή δεν παίρνει άδεια μέχρι να διορθωθεί").into(),
                        ));
                        continue;
                    };
                    let mut found = Vec::new();
                    let parsed = parse_app(entry, layer, &mut |key, m| found.push((key.map(str::to_owned), m)));
                    for (key, m) in found {
                        // What was not understood is denied (`parse_app`).
                        if let Some(k) = key.as_deref().and_then(Key::parse)
                            && parsed.get(&k) == Some(&Value::Deny)
                        {
                            out.invalid.insert((id.clone(), k));
                        }
                        out.problems.push(problem(Some(id), key.as_deref(), m));
                    }
                    out.apps.insert(id.clone(), parsed);
                }
            }
            ("all", toml::Value::Table(entry)) if layer == Layer::System => {
                let mut found = Vec::new();
                let parsed = parse_app(entry, layer, &mut |key, m| found.push((key.map(str::to_owned), m)));
                out.problems.extend(found.into_iter().map(|(key, m)| problem(Some("all"), key.as_deref(), m)));
                out.apps.insert("*".into(), parsed);
            }
            ("homer", toml::Value::Table(t)) => {
                out.homer = parse_homer(t, layer, &mut |key, m| out.problems.push(problem(None, key, m)));
            }
            ("apps", _) | ("all", _) | ("homer", _) => {
                out.broken = true;
                out.problems.push(problem(
                    None,
                    Some(k),
                    either(
                        "must be a table; every app is denied until it is fixed",
                        "πρέπει να είναι πίνακας· καμία εφαρμογή δεν παίρνει άδεια μέχρι να διορθωθεί",
                    )
                    .into(),
                ));
            }
            _ => out.problems.push(problem(
                None,
                Some(k),
                either("is not something this file can hold; ignored", "δεν ανήκει σε αυτό το αρχείο· αγνοείται")
                    .into(),
            )),
        }
    }
    out
}

fn parse_homer(t: &toml::Table, layer: Layer, problem: &mut dyn FnMut(Option<&str>, String)) -> HomerSection {
    let mut s = HomerSection::default();
    for (k, v) in t {
        match k.as_str() {
            "control" => match (layer, v.as_bool()) {
                (_, None) => {
                    problem(
                        Some("control"),
                        say!(
                            "{v} must be true or false; treated as off",
                            "το {v} πρέπει να είναι true ή false· θεωρείται ανενεργό"
                        ),
                    );
                    s.control = Some(false);
                }
                (Layer::System, Some(true)) => problem(
                    Some("control"),
                    either(
                        "the computer's file can only switch this off; ignored",
                        "το αρχείο του υπολογιστή μπορεί μόνο να το απενεργοποιήσει· αγνοείται",
                    )
                    .into(),
                ),
                (Layer::System, Some(false)) => s.control = Some(false),
                (Layer::User, Some(b)) => s.control = Some(b),
            },
            key @ ("screen" | "notifications") => {
                let Some(value) = v.as_str().and_then(Value::parse) else {
                    problem(
                        Some(key),
                        say!(
                            "{v} is not a value Iliada knows (use allow, deny or ask); ignored",
                            "η Ιλιάδα δεν γνωρίζει την τιμή {v} (γράψτε allow, deny ή ask)· αγνοείται"
                        ),
                    );
                    continue;
                };
                let slot = if key == "screen" { &mut s.screen } else { &mut s.notifications };
                match layer {
                    Layer::System if value == Value::Deny => *slot = Some(Value::Deny),
                    Layer::System => problem(
                        Some(key),
                        say!(
                            "\"{value}\" cannot be a limit (use deny); ignored",
                            "το \"{value}\" δεν μπορεί να είναι όριο (γράψτε deny)· αγνοείται"
                        ),
                    ),
                    Layer::User if matches!(value, Value::Allow | Value::Deny | Value::Ask) => *slot = Some(value),
                    Layer::User => problem(
                        Some(key),
                        say!(
                            "\"{value}\" does not apply here (use allow, deny or ask); ignored",
                            "το \"{value}\" δεν ισχύει εδώ (γράψτε allow, deny ή ask)· αγνοείται"
                        ),
                    ),
                }
            }
            _ => problem(
                Some(k),
                either("is not something [homer] can hold; ignored", "δεν ανήκει στο [homer]· αγνοείται").into(),
            ),
        }
    }
    s
}

fn parse_app(entry: &toml::Table, layer: Layer, problem: &mut dyn FnMut(Option<&str>, String)) -> BTreeMap<Key, Value> {
    let mut out = BTreeMap::new();
    for (k, v) in entry {
        if INFORMATIONAL.contains(&k.as_str()) {
            continue;
        }
        let Some(key) = Key::parse(k) else {
            problem(
                Some(k),
                either(
                    "is not a capability Iliada knows; ignored (it grants nothing)",
                    "η Ιλιάδα δεν γνωρίζει αυτή την άδεια· αγνοείται (δεν επιτρέπει τίποτα)",
                )
                .into(),
            );
            continue;
        };
        let Some(value) = v.as_str().and_then(Value::parse) else {
            problem(
                Some(k),
                say!(
                    "{v} is not a value Iliada knows (use {}); denied until it is fixed",
                    "η Ιλιάδα δεν γνωρίζει την τιμή {v} (γράψτε {})· δεν επιτρέπεται μέχρι να διορθωθεί",
                    shown_choices(key)
                ),
            );
            out.insert(key, Value::Deny);
            continue;
        };
        match layer {
            Layer::System => {
                let ok = value == Value::Deny || (value == Value::ReadOnly && key.folder().is_some());
                if !ok {
                    let alt =
                        if key.folder().is_some() { either(" or \"read-only\"", " ή \"read-only\"") } else { "" };
                    problem(
                        Some(k),
                        say!(
                            "\"{value}\" cannot be a limit (use \"deny\"{alt}); ignored",
                            "το \"{value}\" δεν μπορεί να είναι όριο (γράψτε \"deny\"{alt})· αγνοείται"
                        ),
                    );
                    continue;
                }
                out.insert(key, value);
            }
            Layer::User => match key.rule() {
                Rule::Decided { .. } => {
                    // `not-requested` is what Iliada writes for undeclared capabilities.
                    if value == Value::NotRequested {
                        continue;
                    }
                    if !choices(key).contains(&value) {
                        problem(
                            Some(k),
                            say!(
                                "\"{value}\" does not apply here (use {}); denied until it is fixed",
                                "το \"{value}\" δεν ισχύει εδώ (γράψτε {})· δεν επιτρέπεται μέχρι να διορθωθεί",
                                shown_choices(key)
                            ),
                        );
                        out.insert(key, Value::Deny);
                        continue;
                    }
                    out.insert(key, value);
                }
                Rule::Never { why } => {
                    if value != Value::Deny {
                        problem(
                            Some(k),
                            say!(
                                "stays \"deny\": Iliada has no way to give apps this ({why})",
                                "μένει \"deny\": η Ιλιάδα δεν έχει τρόπο να το δώσει σε εφαρμογές ({why})"
                            ),
                        );
                    }
                }
                Rule::NotRestrictedYet { why } => {
                    if value != Value::Unrestricted {
                        problem(
                            Some(k),
                            say!(
                                "stays \"unrestricted\": Iliada cannot restrict this yet ({why})",
                                "μένει \"unrestricted\": η Ιλιάδα δεν μπορεί ακόμη να το περιορίσει ({why})"
                            ),
                        );
                    }
                }
            },
        }
    }
    out
}

fn read(path: &Path, layer: Layer) -> Loaded {
    match std::fs::read_to_string(path) {
        Ok(t) => parse(&t, &path.display().to_string(), layer),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Loaded::default(),
        Err(e) => Loaded {
            exists: true,
            broken: true,
            problems: vec![Problem {
                file: path.display().to_string(),
                app: None,
                key: None,
                message: say!(
                    "cannot be read ({e}); every app is denied until it can",
                    "δεν διαβάζεται ({e})· καμία εφαρμογή δεν παίρνει άδεια μέχρι να διαβαστεί"
                ),
            }],
            ..Loaded::default()
        },
    }
}

// ---------------------------------------------------------------------------
// What an app gets

/// Who decided a capability's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DecidedBy {
    /// The person (their file).
    You,
    /// Nobody yet: Iliada's default.
    Default,
    /// The computer's limits (`/etc/iliada/permissions.toml`).
    System,
    /// The app doesn't declare it.
    Declaration,
    /// Fixed by how Iliada works today (see `note`).
    Iliada,
    /// A permissions file could not be read, so it is denied.
    BrokenFile,
}

/// One capability of one app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub key: Key,
    /// What the app gets now. `ask`: nothing until the person answers at
    /// the next launch.
    pub value: Value,
    /// What the person's file says (or Iliada's default), before limits.
    pub setting: Value,
    pub decided_by: DecidedBy,
    /// Whether Iliada enforces `value`. `false` means the app may be able
    /// to do it whatever the file says (see `note`).
    pub enforced: bool,
    /// Whether the person can change it.
    pub changeable: bool,
    /// Exactly what it reaches: a folder's path and mode, the network's reach.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The app's own reason, when it declares it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
}

/// Everything about one app's access: the capability card.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppReport {
    pub id: String,
    pub name: String,
    pub source: Source,
    pub sandboxed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolation: Option<IsolationTier>,
    /// What it can touch now, in a few words each.
    pub summary: Vec<String>,
    /// What it could do at worst, in one sentence.
    pub worst_case: String,
    /// What it can do, in plain sentences (generated from the capabilities).
    pub risk: Vec<String>,
    /// What every sandboxed app always has.
    pub always: Vec<String>,
    /// Capabilities still to be asked about at the next launch.
    pub asks: Vec<Key>,
    /// Every capability, by its key.
    pub capabilities: BTreeMap<&'static str, Entry>,
    /// A Search extension: its keyword, and whether it is on and online.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<SearchReport>,
}

/// A Search extension's part of the card (ADR 0009). It only ever learns
/// what the person types after its keyword.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchReport {
    pub keyword: String,
    pub title: String,
    /// Turned on in Settings (and not waiting for a new keyword).
    pub enabled: bool,
    /// Search sends it queries now.
    pub active: bool,
    /// It can use the internet (declared, and allowed by the files).
    pub internet: bool,
    /// The extension that has this keyword: this one needs a new one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clashes_with: Option<String>,
}

impl SearchReport {
    /// One line for the file and the command line.
    pub fn sentence(&self) -> String {
        let mut s = format!("a Search extension: it sees only what you type after \"{} \"", self.keyword);
        s.push_str(if self.internet { ", and can use the internet" } else { ", with no internet" });
        if let Some(by) = &self.clashes_with {
            s.push_str(&format!("; waiting for a new keyword (\"{}\" is used by {by})", self.keyword));
        } else if !self.enabled {
            s.push_str("; turned off in Settings");
        }
        s
    }
}

impl AppReport {
    pub fn get(&self, key: Key) -> &Entry {
        &self.capabilities[key.name()]
    }
}

/// Where a person's folder is (`~/.config/user-dirs.dirs`, default
/// `~/<Name>`). A folder outside the home (or the home itself) is never
/// handed out.
pub fn user_dir(home: &Path, config_home: &Path, d: KnownDir) -> Option<PathBuf> {
    let key = format!("{}=", d.xdg_key());
    let configured = std::fs::read_to_string(config_home.join("user-dirs.dirs"))
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.trim().strip_prefix(&key).map(|v| v.trim_matches('"').to_owned())));
    let path = match configured {
        Some(v) => PathBuf::from(v.replace("$HOME", &home.display().to_string())),
        None => home.join(d.name()),
    };
    let escapes = path.components().any(|c| c == std::path::Component::ParentDir);
    (path.starts_with(home) && path != home && !escapes).then_some(path)
}

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The person's answers and the computer's limits.
#[derive(Debug, Clone)]
pub struct Policy {
    pub user_path: Option<PathBuf>,
    pub system_path: PathBuf,
    pub user: Loaded,
    pub system: Loaded,
    home: Option<PathBuf>,
    config_home: Option<PathBuf>,
    /// Answers brought over from the old file, not written yet.
    pub migrated: bool,
}

impl Policy {
    /// `$XDG_CONFIG_HOME/iliada/permissions.toml`.
    pub fn default_user_path() -> Option<PathBuf> {
        Some(Self::config_home()?.join("iliada/permissions.toml"))
    }

    pub(crate) fn config_home() -> Option<PathBuf> {
        env_path("XDG_CONFIG_HOME").or_else(|| Some(env_path("HOME")?.join(".config")))
    }

    /// Where answers were kept before this file (`~/.local/share/iliada/permissions.toml`).
    pub fn legacy_path() -> Option<PathBuf> {
        let data = env_path("XDG_DATA_HOME").or_else(|| Some(env_path("HOME")?.join(".local/share")))?;
        Some(data.join("iliada/permissions.toml"))
    }

    /// This person's policy, from the usual places.
    pub fn load() -> Self {
        let system = env_path("ILIADA_SYSTEM_PERMISSIONS").unwrap_or_else(|| SYSTEM_PATH.into());
        Self::load_from(Self::default_user_path(), system, Self::legacy_path(), env_path("HOME"), Self::config_home())
    }

    pub fn load_from(
        user_path: Option<PathBuf>,
        system_path: PathBuf,
        legacy: Option<PathBuf>,
        home: Option<PathBuf>,
        config_home: Option<PathBuf>,
    ) -> Self {
        let mut user = user_path.as_deref().map(|p| read(p, Layer::User)).unwrap_or_default();
        let mut migrated = false;
        if !user.exists
            && let Some(old) = legacy
            && let Ok(text) = std::fs::read_to_string(&old)
            && let Ok(t) = text.parse::<toml::Table>()
        {
            // The old file: `["app"]` then `"files.pictures" = "allow"`.
            for (app, entry) in t {
                let toml::Value::Table(entry) = entry else { continue };
                let mut answers = BTreeMap::new();
                for (k, v) in entry {
                    let (Some(key), Some(v)) = (Key::parse(&k), v.as_str()) else { continue };
                    if !matches!(key.rule(), Rule::Decided { .. }) {
                        continue;
                    }
                    let value = match v {
                        "allow" if key.folder().is_some() => Value::ReadWrite,
                        "allow" => Value::Allow,
                        _ => Value::Deny,
                    };
                    answers.insert(key, value);
                }
                if !answers.is_empty() {
                    user.apps.insert(app, answers);
                    migrated = true;
                }
            }
        }
        let system = read(&system_path, Layer::System);
        Self { user_path, system_path, user, system, home, config_home, migrated }
    }

    /// Both files could be read (problems with single values may remain).
    pub fn readable(&self) -> bool {
        !self.user.broken && !self.system.broken
    }

    /// Homer may use other apps at all. Off if the person switched it off,
    /// an administrator did, or a file cannot be read.
    pub fn homer_enabled(&self) -> bool {
        self.readable() && self.user.homer.control.unwrap_or(true) && self.system.homer.control != Some(false)
    }

    /// An administrator has switched Homer's app control off for everyone.
    pub fn homer_forced_off(&self) -> bool {
        self.system.homer.control == Some(false)
    }

    pub fn set_homer_enabled(&mut self, on: bool) {
        self.user.homer.control = Some(on);
    }

    /// What Homer may do with the whole screen (screenshots, the virtual
    /// mouse and keyboard). The computer can only deny it.
    pub fn screen_control(&self) -> Value {
        if !self.readable() || self.system.homer.screen == Some(Value::Deny) || self.system.homer.control == Some(false)
        {
            return Value::Deny;
        }
        self.user.homer.screen.unwrap_or(Value::Ask)
    }

    /// Whether Homer may read the person's notifications (allow, deny, or
    /// ask each time). The computer can only deny it. Unlike using other
    /// apps, this does not depend on `control`: it is Homer reading, not
    /// acting.
    pub fn homer_notifications(&self) -> Value {
        if !self.readable() || self.system.homer.notifications == Some(Value::Deny) {
            return Value::Deny;
        }
        self.user.homer.notifications.unwrap_or(Value::Ask)
    }

    /// Set it (allow, deny or ask; anything else is ignored).
    pub fn set_homer_notifications(&mut self, v: Value) {
        if matches!(v, Value::Allow | Value::Deny | Value::Ask) {
            self.user.homer.notifications = Some(v);
        }
    }

    pub fn problems(&self) -> Vec<Problem> {
        self.system.problems.iter().chain(&self.user.problems).cloned().collect()
    }

    /// The person's own answer.
    pub fn answer(&self, app: &str, key: Key) -> Option<Value> {
        self.user.apps.get(app)?.get(&key).copied()
    }

    /// The computer's limit for `app`'s `key`, if any (the narrower of the
    /// app's own and `[all]`).
    pub fn limit(&self, app: &str, key: Key) -> Option<Value> {
        let get = |a: &str| self.system.apps.get(a).and_then(|m| m.get(&key)).copied();
        match (get(app), get("*")) {
            (Some(Value::Deny), _) | (_, Some(Value::Deny)) => Some(Value::Deny),
            (Some(v), _) | (_, Some(v)) => Some(v),
            _ => None,
        }
    }

    /// Record an answer (in memory; [`Policy::save`] or [`Policy::edit`]
    /// writes it). Refuses what the app doesn't declare, what Iliada can't
    /// enforce, and any change while the file can't be read.
    pub fn set(&mut self, app: &AppFacts, key: Key, value: Value) -> Result<(), String> {
        if self.user.broken {
            return Err(either(
                "the permissions file has a mistake: fix it, or reset it, first",
                "το αρχείο αδειών έχει λάθος: διορθώστε το ή επαναφέρετέ το πρώτα",
            )
            .into());
        }
        if !app.source.sandboxed() && !key.always_decided() {
            return Err(say!(
                "{} runs as you, outside any sandbox: Iliada cannot limit it",
                "{}: τρέχει ως εσείς, έξω από κάθε απομόνωση, και η Ιλιάδα δεν μπορεί να την περιορίσει",
                app.name
            ));
        }
        match key.rule() {
            Rule::Never { why } => {
                return Err(say!(
                    "{}: Iliada never gives apps this ({why})",
                    "{}: η Ιλιάδα δεν το δίνει ποτέ σε εφαρμογές ({why})",
                    key.label()
                ));
            }
            Rule::NotRestrictedYet { why } => {
                return Err(say!(
                    "{}: Iliada cannot restrict this yet ({why})",
                    "{}: η Ιλιάδα δεν μπορεί ακόμη να το περιορίσει ({why})",
                    key.label()
                ));
            }
            Rule::Decided { .. } => {}
        }
        if !app.declares(key) && !key.always_decided() {
            return Err(say!(
                "{} does not ask for {}, so it never gets it",
                "{}: δεν ζητά την άδεια «{}», οπότε δεν την παίρνει ποτέ",
                app.name,
                key.phrase()
            ));
        }
        if !choices(key).contains(&value) {
            let shown = choices(key).iter().map(|v| v.name()).collect::<Vec<_>>().join(", ");
            return Err(say!("{} can be {shown}", "{}: μπορεί να είναι {shown}", key.name()));
        }
        self.user.apps.entry(app.id.clone()).or_default().insert(key, value);
        Ok(())
    }

    /// This person's answers for one app.
    pub fn answers_of(&self, app: &str) -> Vec<(Key, Value)> {
        self.user.apps.get(app).map(|a| a.iter().map(|(k, v)| (*k, *v)).collect()).unwrap_or_default()
    }

    /// Put back answers kept elsewhere (an app's data in the Trash). An
    /// answer given since stays as it is.
    pub fn restore_answers(&mut self, app: &str, answers: &[(Key, Value)]) {
        if answers.is_empty() {
            return;
        }
        let mine = self.user.apps.entry(app.to_owned()).or_default();
        for (k, v) in answers {
            mine.entry(*k).or_insert(*v);
        }
    }

    /// Forget answers (asked again next time): one app's, or everyone's.
    pub fn reset(&mut self, app: Option<&str>) {
        match app {
            Some(a) => {
                self.user.apps.remove(a);
            }
            None => self.user.apps.clear(),
        }
        if app.is_none() {
            // A full reset starts a clean file, even from a broken one.
            self.user.broken = false;
            self.user.problems.clear();
            self.user.homer = HomerSection::default();
        }
    }

    /// What `app` gets, exactly.
    pub fn report(&self, app: &AppFacts) -> AppReport {
        let mut caps: BTreeMap<&'static str, Entry> = BTreeMap::new();
        let tier = app.isolation.unwrap_or_default();
        for key in Key::ALL {
            let mut e = Entry {
                key,
                value: Value::Deny,
                setting: Value::Deny,
                decided_by: DecidedBy::Iliada,
                enforced: true,
                changeable: false,
                scope: None,
                note: None,
                purpose: app.declared.get(&key).filter(|p| !p.is_empty()).cloned(),
            };
            if !app.source.sandboxed() && !key.always_decided() {
                e.value = Value::Unrestricted;
                e.setting = Value::Unrestricted;
                e.enforced = false;
                e.note = Some(
                    either(
                        "runs as you, outside any sandbox: it can do whatever you can",
                        "τρέχει ως εσείς, έξω από κάθε απομόνωση: μπορεί ό,τι μπορείτε κι εσείς",
                    )
                    .into(),
                );
                caps.insert(key.name(), e);
                continue;
            }
            match key.rule() {
                Rule::Never { why } => e.note = Some(why.into()),
                Rule::NotRestrictedYet { why } => {
                    e.value = Value::Unrestricted;
                    e.setting = Value::Unrestricted;
                    e.enforced = false;
                    e.note = Some(say!("not restricted yet: {why}", "δεν περιορίζεται ακόμη: {why}"));
                }
                Rule::Decided { default } => {
                    if !app.declares(key) && !key.always_decided() {
                        e.value = Value::NotRequested;
                        e.setting = Value::NotRequested;
                        e.decided_by = DecidedBy::Declaration;
                    } else if !self.readable() {
                        e.setting = self.answer(&app.id, key).unwrap_or(default);
                        e.decided_by = DecidedBy::BrokenFile;
                        e.note = Some(
                            either(
                                "denied until the permissions file is fixed",
                                "δεν επιτρέπεται μέχρι να διορθωθεί το αρχείο αδειών",
                            )
                            .into(),
                        );
                        e.changeable = true;
                    } else {
                        e.changeable = true;
                        let (setting, by) = match self.answer(&app.id, key) {
                            Some(v) => (v, DecidedBy::You),
                            None => (default, DecidedBy::Default),
                        };
                        e.setting = setting;
                        e.value = setting;
                        e.decided_by = by;
                        if self.user.invalid.contains(&(app.id.clone(), key)) {
                            e.decided_by = DecidedBy::BrokenFile;
                            e.note = Some(
                                either(
                                    "the file's value was not understood, so it is denied",
                                    "η τιμή στο αρχείο δεν έγινε κατανοητή, οπότε δεν επιτρέπεται",
                                )
                                .into(),
                            );
                        }
                        match (self.limit(&app.id, key), setting) {
                            (Some(Value::Deny), s) if s != Value::Deny => {
                                e.value = Value::Deny;
                                e.decided_by = DecidedBy::System;
                                e.note = Some(
                                    either(
                                        "an administrator turned this off on this computer",
                                        "ένας διαχειριστής το απενεργοποίησε σε αυτόν τον υπολογιστή",
                                    )
                                    .into(),
                                );
                            }
                            (Some(Value::ReadOnly), Value::ReadWrite | Value::Ask) => {
                                if setting == Value::ReadWrite {
                                    e.value = Value::ReadOnly;
                                    e.decided_by = DecidedBy::System;
                                }
                                e.note = Some(
                                    either(
                                        "an administrator limited this folder to reading on this computer",
                                        "ένας διαχειριστής επιτρέπει μόνο ανάγνωση αυτού του φακέλου",
                                    )
                                    .into(),
                                );
                            }
                            _ => {}
                        }
                    }
                }
            }
            caps.insert(key.name(), e);
        }

        if app.source.sandboxed() {
            adjust_for_how_sandboxes_work(&mut caps, tier);
            for d in KnownDir::ALL {
                let path = match (&self.home, &self.config_home) {
                    (Some(h), Some(c)) => user_dir(h, c, d),
                    _ => None,
                };
                let shown = path.map(|p| p.display().to_string()).unwrap_or_else(|| format!("~/{}", d.name()));
                let e = caps.get_mut(Key::Folder(d).name()).expect("every key is present");
                e.scope = match e.value {
                    Value::ReadWrite => Some(say!(
                        "{shown} and everything in it: read, change, delete",
                        "{shown} και όλα όσα περιέχει: ανάγνωση, αλλαγή, διαγραφή"
                    )),
                    Value::ReadOnly => Some(say!(
                        "{shown} and everything in it: read only",
                        "{shown} και όλα όσα περιέχει: μόνο ανάγνωση"
                    )),
                    _ => None,
                };
            }
        }
        let always = if app.source.sandboxed() {
            let data = self
                .home
                .as_ref()
                .map(|h| h.join(".local/share/iliada/apps").join(&app.id).display().to_string())
                .unwrap_or_else(|| format!("~/.local/share/iliada/apps/{}", app.id));
            vec![
                say!(
                    "its own private folder, {data} (read, change, delete)",
                    "ο δικός της ιδιωτικός φάκελος, {data} (ανάγνωση, αλλαγή, διαγραφή)"
                ),
                either(
                    "files you open with it, one by one (read and change)",
                    "τα αρχεία που ανοίγετε με αυτήν, ένα ένα (ανάγνωση και αλλαγή)",
                )
                .into(),
                either("a window on your screen", "ένα παράθυρο στην οθόνη σας").into(),
            ]
        } else {
            vec![
                either(
                    "everything you can do: all your files, the internet, every device you can use",
                    "ό,τι μπορείτε κι εσείς: όλα τα αρχεία σας, το διαδίκτυο, κάθε συσκευή σας",
                )
                .into(),
            ]
        };
        let asks = caps.values().filter(|e| e.value == Value::Ask && !e.key.always_decided()).map(|e| e.key).collect();
        let mut r = AppReport {
            id: app.id.clone(),
            name: app.name.clone(),
            source: app.source,
            sandboxed: app.source.sandboxed(),
            isolation: app.isolation,
            summary: Vec::new(),
            worst_case: String::new(),
            risk: Vec::new(),
            always,
            asks,
            capabilities: caps,
            search: None,
        };
        describe(&mut r);
        if let Some(ext) = &app.search {
            let internet = app.source.sandboxed() && r.get(Key::Network).value.grants();
            r.summary.push(say!(
                "what you type after \"{}\" in Search",
                "ό,τι γράφετε μετά το «{}» στην Αναζήτηση",
                ext.keyword
            ));
            r.search = Some(SearchReport {
                keyword: ext.keyword.clone(),
                title: ext.title.clone(),
                enabled: ext.enabled,
                active: ext.active(),
                internet,
                clashes_with: ext.clashes_with.clone(),
            });
        }
        r
    }

    /// The card agora shows before installing: what the app could do if
    /// everything it asks for were allowed.
    pub fn preview(app: &AppFacts) -> AppReport {
        let mut p = Policy {
            user_path: None,
            system_path: PathBuf::new(),
            user: Loaded::default(),
            system: Loaded::default(),
            home: None,
            config_home: None,
            migrated: false,
        };
        let answers = app
            .declared
            .keys()
            .filter(|k| matches!(k.rule(), Rule::Decided { .. }))
            .map(|k| (*k, if k.folder().is_some() { Value::ReadWrite } else { Value::Allow }))
            .collect();
        p.user.apps.insert(app.id.clone(), answers);
        p.report(app)
    }

    /// The person's file, as Iliada writes it: every app in `apps`, plus
    /// answers kept for apps that are not installed now.
    pub fn render(&self, apps: &[AppFacts]) -> String {
        // English in every language, like the names and values around it: the
        // file is also written by services, and must not change back and forth.
        lang::with(false, || self.render_in_english(apps))
    }

    fn render_in_english(&self, apps: &[AppFacts]) -> String {
        let mut s = String::from(HEADER);
        s.push_str(&format!("version = {FORMAT_VERSION}\n"));
        s.push_str(&render_homer(&self.user.homer, self.system.homer.control == Some(false)));
        let mut seen = BTreeSet::new();
        let mut sorted: Vec<&AppFacts> = apps.iter().collect();
        sorted.sort_by_key(|a| (!a.source.sandboxed(), a.name.to_lowercase()));
        let width = Key::ALL.iter().map(|k| key_name(*k).len()).max().unwrap_or(0);
        for app in sorted {
            if !seen.insert(app.id.clone()) {
                continue;
            }
            s.push('\n');
            s.push_str(&format!("[apps.{}]\n", quote(&app.id)));
            s.push_str(&format!("name = {}\n", quote(&app.name)));
            s.push_str(&format!("source = {}\n", quote(app.source.name())));
            if !app.source.sandboxed() {
                s.push_str("all = \"unrestricted\"  # runs as you, outside any sandbox: it can do whatever you can\n");
                let r = self.report(app);
                let e = r.get(Key::ControlledByHomer);
                s.push_str(&format!("controlled_by_homer = {:<8}  # {}\n", quote(e.setting.name()), file_comment(e)));
                continue;
            }
            let r = self.report(app);
            if let Some(t) = app.isolation {
                let t = match t {
                    IsolationTier::Namespace => "sandbox",
                    IsolationTier::MicroVm => "micro-vm",
                };
                s.push_str(&format!("isolation = {}\n", quote(t)));
            }
            if let Some(ext) = &r.search {
                s.push_str(&format!("search_extension = {}  # {}\n", quote(&ext.keyword), ext.sentence()));
            }
            s.push_str(&format!("worst_case = {}\n", quote(&r.worst_case)));
            s.push_str("risk = [\n");
            for line in &r.risk {
                s.push_str(&format!("  {},\n", quote(line)));
            }
            s.push_str("]\n");
            for key in Key::ALL {
                let e = r.get(key);
                let k = key_name(key);
                let line = format!("{k}{} = {}", " ".repeat(width - k.len()), quote(e.setting.name()));
                let comment = file_comment(e);
                if comment.is_empty() {
                    s.push_str(&format!("{line}\n"));
                } else {
                    s.push_str(&format!("{line:<pad$}  # {comment}\n", pad = width + 18));
                }
            }
        }
        for (id, answers) in &self.user.apps {
            if seen.contains(id) || answers.is_empty() {
                continue;
            }
            s.push('\n');
            let what = if id.starts_with(OWN_BROWSING) {
                "Homer in the browser you use, signed in as you"
            } else {
                "not installed now; kept for when it is"
            };
            s.push_str(&format!("[apps.{}]  # {what}\n", quote(id)));
            for (k, v) in answers {
                s.push_str(&format!("{} = {}\n", key_name(*k), quote(v.name())));
            }
        }
        s
    }

    /// Write the person's file (atomically). Refuses while it can't be read,
    /// so a mistake is never overwritten with defaults.
    pub fn save(&mut self, apps: &[AppFacts]) -> std::io::Result<()> {
        if self.user.broken {
            return Err(std::io::Error::other("the permissions file has a mistake; it was left as it is"));
        }
        let Some(path) = &self.user_path else { return Err(std::io::Error::other("HOME is not set")) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = self.render(apps);
        if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
            self.migrated = false;
            return Ok(());
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)?;
        self.user.exists = true;
        self.migrated = false;
        Ok(())
    }

    /// Change answers safely while other programs may be writing too:
    /// lock, re-read the file, change, write.
    pub fn edit(
        &mut self,
        apps: &[AppFacts],
        change: impl FnOnce(&mut Policy) -> Result<(), String>,
    ) -> Result<(), String> {
        let path = self.user_path.clone().ok_or("HOME is not set")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("toml.lock"))
            .map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;
        let mut fresh =
            Policy::load_from(Some(path), self.system_path.clone(), None, self.home.clone(), self.config_home.clone());
        if self.migrated && !fresh.user.exists {
            // Answers brought over from the old file are only in memory so far.
            fresh.user.apps = self.user.apps.clone();
        }
        change(&mut fresh)?;
        fresh.save(apps).map_err(|e| e.to_string())?;
        *self = fresh;
        Ok(())
    }
}

/// What sandboxes really do, beyond the person's answers.
fn adjust_for_how_sandboxes_work(caps: &mut BTreeMap<&'static str, Entry>, tier: IsolationTier) {
    fn get<'a>(caps: &'a mut BTreeMap<&'static str, Entry>, k: Key) -> &'a mut Entry {
        caps.get_mut(k.name()).expect("every key is present")
    }
    let value = |caps: &BTreeMap<&'static str, Entry>, k: Key| caps[k.name()].value;
    // A micro-VM has no camera yet.
    if tier == IsolationTier::MicroVm && get(caps, Key::Camera).value == Value::Allow {
        let e = get(caps, Key::Camera);
        e.value = Value::Deny;
        e.decided_by = DecidedBy::Iliada;
        e.note = Some(either("no camera in a micro-VM yet", "δεν υπάρχει ακόμη κάμερα σε micro-VM").into());
    }
    // One sound-server connection carries both playing and recording.
    let sound = value(caps, Key::Sound) == Value::Allow;
    let mic = value(caps, Key::Microphone) == Value::Allow;
    if sound && !mic {
        let e = get(caps, Key::Microphone);
        e.value = Value::Unrestricted;
        e.enforced = false;
        e.note = Some(
            either("not restricted while sound is allowed: one connection to the sound server carries both playing and recording, so deny sound to block the microphone", "δεν περιορίζεται όσο επιτρέπεται ο ήχος: η ίδια σύνδεση κάνει και αναπαραγωγή και εγγραφή, οπότε απενεργοποιήστε τον ήχο για να αποκλείσετε το μικρόφωνο").into(),
        );
    }
    if mic && !sound {
        let e = get(caps, Key::Sound);
        e.value = Value::Unrestricted;
        e.enforced = false;
        e.note = Some(
            either(
                "allowed with the microphone: one connection to the sound server carries both",
                "επιτρέπεται μαζί με το μικρόφωνο: η ίδια σύνδεση κάνει και τα δύο",
            )
            .into(),
        );
    }
    if get(caps, Key::Network).value == Value::Allow {
        get(caps, Key::Network).scope = Some(match tier {
            IsolationTier::Namespace => either(
                "any address: the internet, your local network, and programs listening on this computer",
                "κάθε διεύθυνση: το διαδίκτυο, το τοπικό σας δίκτυο και προγράμματα που ακούν σε αυτόν τον υπολογιστή",
            )
            .into(),
            IsolationTier::MicroVm => either(
                "any address on the internet and your local network (not this computer's own services)",
                "κάθε διεύθυνση στο διαδίκτυο και στο τοπικό σας δίκτυο (όχι οι υπηρεσίες αυτού του υπολογιστή)",
            )
            .into(),
        });
        if tier == IsolationTier::Namespace {
            let e = get(caps, Key::OtherApps);
            e.value = Value::Unrestricted;
            e.setting = Value::Deny;
            e.enforced = false;
            e.note = Some(
                either("only over the network: it shares this computer's network, so it can reach programs listening on this computer", "μόνο μέσω δικτύου: μοιράζεται το δίκτυο του υπολογιστή, οπότε φτάνει σε προγράμματα που ακούν σε αυτόν").into(),
            );
        }
        get(caps, Key::Location).note = Some(
            either(
                "no location service, but with the internet it can guess your rough location from your address",
                "δεν υπάρχει υπηρεσία τοποθεσίας, αλλά από το διαδίκτυο μπορεί να μαντέψει περίπου πού βρίσκεστε",
            )
            .into(),
        );
    }
}

/// The comment after a value in the file.
fn file_comment(e: &Entry) -> String {
    let mut c = Vec::new();
    match (e.key.rule(), e.decided_by) {
        (_, DecidedBy::Declaration) => c.push("the app does not ask for this".to_owned()),
        (Rule::Never { .. }, _) => c.push("fixed".to_owned()),
        (Rule::NotRestrictedYet { .. }, _) => c.push("NOT RESTRICTED YET".to_owned()),
        _ => c.push(choices(e.key).iter().map(|v| v.name()).collect::<Vec<_>>().join(" | ")),
    }
    if e.value != e.setting {
        c.push(format!("in effect: {}", e.value));
    }
    if let Some(n) = &e.note
        && !matches!(e.key.rule(), Rule::NotRestrictedYet { .. })
    {
        c.push(n.clone());
    } else if let Rule::NotRestrictedYet { why } = e.key.rule() {
        c.push(why.to_owned());
    }
    c.join("; ")
}

fn key_name(k: Key) -> String {
    let n = k.name();
    if n.contains('.') { quote(n) } else { n.to_owned() }
}

/// A TOML basic string.
fn quote(s: &str) -> String {
    toml::Value::String(s.to_owned()).to_string()
}

fn render_homer(user: &HomerSection, system_off: bool) -> String {
    let on = user.control.unwrap_or(true);
    let screen = user.screen.unwrap_or(Value::Ask);
    let notifications = user.notifications.unwrap_or(Value::Ask);
    let mut s = String::from(
        "
[homer]
         # Homer may use other apps at all (Settings > Homer > Use other apps).
",
    );
    s.push_str(&format!(
        "control = {on}
"
    ));
    if system_off {
        s.push_str(
            "# in effect: false (an administrator turned this off on this computer)
",
        );
    }
    s.push_str(
        "# Screenshots and the virtual mouse and keyboard, for apps with no accessibility.
         # allow | deny | ask
",
    );
    s.push_str(&format!(
        "screen = {}
",
        quote(screen.name())
    ));
    s.push_str(
        "# Reading your notifications (Settings > Notifications): what they say
         # can be private. allow | deny | ask (asked each time)
",
    );
    s.push_str(&format!(
        "notifications = {}
",
        quote(notifications.name())
    ));
    s
}

const HEADER: &str = "\
# What every app may use on this computer, for you. One table per app.
#
# Iliada reads this file every time an app opens, and writes it when you
# answer a permission question, change Settings > Privacy, run
# `iliada permissions set`, or confirm a change Homer proposes. You can edit
# the values by hand: changes apply the next time the app opens. Iliada
# rewrites everything else (names, risk, worst_case, comments) from the
# values, so the summaries always match what is enforced.
#
# Values:
#   allow, deny       the app may, or may not, use it
#   read-write        a folder: read, change and delete everything in it
#   read-only         a folder: read it, change nothing
#   ask               not decided: asked the next time the app opens
#   not-requested     the app does not ask for it, so it never gets it
#   unrestricted      Iliada cannot restrict this yet (said, not hidden)
# A value marked `fixed` is how Iliada works and cannot be changed here.
# `in effect:` shows where the computer's limits or the sandbox give less
# (or, marked NOT RESTRICTED, more) than the value says.
#
# Every sandboxed app also always has its own private folder
# (~/.local/share/iliada/apps/<id>), the files you open with it, and a window.
# Built-in programs and command-line tools are not sandboxed: they can do
# whatever you can.
#
# Safety: if this file cannot be read, every app is denied everything you
# decide here until it is fixed (`iliada permissions check` says where).
# A value Iliada does not understand denies that one thing.
#
# The computer's administrator can narrow any of this for everyone in
# /etc/iliada/permissions.toml; that always wins.
# Machine-readable: `iliada permissions --json` (docs/permissions-schema.md).
#
# [homer] is the global switch for Homer using other apps (Settings >
# Homer > Use other apps), `screen` for screenshots and the virtual
# mouse and keyboard, and `notifications` for reading your notifications.
# `controlled_by_homer` on each app is whether Homer
# may use that app (allow, deny or ask). It is decided for every app,
# including built-in ones.

";

// ---------------------------------------------------------------------------
// Plain words

/// Fill in a report's summary, risk and worst case from its capabilities.
fn describe(r: &mut AppReport) {
    if !r.sandboxed {
        r.summary =
            vec![either("Everything you can reach (not sandboxed)", "Ό,τι μπορείτε κι εσείς (χωρίς απομόνωση)").into()];
        r.worst_case = either("It runs as you, outside any sandbox: it could read, change or delete any of your files and send them anywhere.", "Τρέχει ως εσείς, έξω από κάθε απομόνωση: θα μπορούσε να διαβάσει, να αλλάξει ή να διαγράψει κάθε αρχείο σας και να το στείλει οπουδήποτε.").into();
        r.risk = vec![
            either("Runs as you, outside any sandbox: Iliada cannot limit what it does.", "Τρέχει ως εσείς, έξω από κάθε απομόνωση: η Ιλιάδα δεν μπορεί να περιορίσει τι κάνει.").into(),
            either("Can read, change and delete all of your files, use the internet, and use every device you can.", "Μπορεί να διαβάσει, να αλλάξει και να διαγράψει όλα τα αρχεία σας, να μπει στο διαδίκτυο και να χρησιμοποιήσει κάθε συσκευή σας.").into(),
        ];
        return;
    }
    let v = |k: Key| r.get(k).value;
    let mut summary = Vec::new();
    let mut risk = Vec::new();
    let (mut rw, mut ro, mut asks) = (Vec::new(), Vec::new(), Vec::new());
    for d in KnownDir::ALL {
        match v(Key::Folder(d)) {
            Value::ReadWrite => rw.push(folder_shown(d.shown())),
            Value::ReadOnly => ro.push(folder_shown(d.shown())),
            Value::Ask => asks.push(say!("your {} folder", "φάκελος {}", folder_shown(d.shown()))),
            _ => {}
        }
    }
    for d in &rw {
        summary.push(say!("{d} (read-write)", "{d} (ανάγνωση και αλλαγή)"));
        risk.push(say!(
            "Can read, change and delete everything in your {d} folder.",
            "Μπορεί να διαβάσει, να αλλάξει και να διαγράψει τα πάντα στον φάκελο {d}."
        ));
    }
    for d in &ro {
        summary.push(say!("{d} (read-only)", "{d} (μόνο ανάγνωση)"));
        risk.push(say!(
            "Can read everything in your {d} folder, but not change it.",
            "Μπορεί να διαβάσει τα πάντα στον φάκελο {d}, αλλά όχι να τα αλλάξει."
        ));
    }
    if v(Key::Developer) == Value::Allow {
        rw.push(folder_shown("Projects"));
        summary.push(either("Projects (read-write)", "Projects (ανάγνωση και αλλαγή)").into());
        summary.push(either("Developer tools", "Εργαλεία προγραμματισμού").into());
        risk.push(
            either(
                "Can read, change and delete everything in your Projects folder.",
                "Μπορεί να διαβάσει, να αλλάξει και να διαγράψει τα πάντα στον φάκελο Projects.",
            )
            .into(),
        );
        risk.push(
            either(
                "Can run this computer's programs, such as git, but only inside its own sandbox.",
                "Μπορεί να εκτελεί προγράμματα του υπολογιστή, όπως το git, αλλά μόνο μέσα στη δική της απομόνωση.",
            )
            .into(),
        );
    }
    let net = v(Key::Network) == Value::Allow;
    if net {
        summary.push(either("Internet", "Διαδίκτυο").into());
        risk.push(
            either(
                "Can connect to any address on the internet and send out anything it can read.",
                "Μπορεί να συνδεθεί σε κάθε διεύθυνση στο διαδίκτυο και να στείλει ό,τι μπορεί να διαβάσει.",
            )
            .into(),
        );
        if r.isolation == Some(IsolationTier::Namespace) {
            risk.push(
                either(
                    "Can reach programs listening on this computer and your local network.",
                    "Φτάνει σε προγράμματα που ακούν σε αυτόν τον υπολογιστή και στο τοπικό σας δίκτυο.",
                )
                .into(),
            );
        }
    }
    if v(Key::Camera) == Value::Allow {
        summary.push(either("Camera", "Κάμερα").into());
        risk.push(
            either(
                "Can see through your camera while it is open.",
                "Μπορεί να βλέπει από την κάμερά σας όσο είναι ανοιχτή.",
            )
            .into(),
        );
    }
    match v(Key::Microphone) {
        Value::Allow => {
            summary.push(either("Microphone", "Μικρόφωνο").into());
            risk.push(
                either(
                    "Can record from your microphone while it is open.",
                    "Μπορεί να ηχογραφεί από το μικρόφωνό σας όσο είναι ανοιχτή.",
                )
                .into(),
            );
        }
        Value::Unrestricted => {
            summary.push(either("Microphone (not restricted yet)", "Μικρόφωνο (δεν περιορίζεται ακόμη)").into());
            risk.push(
                either("Could record from your microphone: it may play sound, and Iliada can't separate playing from recording yet.", "Θα μπορούσε να ηχογραφήσει από το μικρόφωνό σας: της επιτρέπεται ο ήχος, και η Ιλιάδα δεν ξεχωρίζει ακόμη την αναπαραγωγή από την εγγραφή.").into(),
            );
        }
        _ => {}
    }
    if v(Key::Sound).grants() {
        summary.push(either("Sound", "Ήχος").into());
    }
    for k in [Key::Developer, Key::Camera, Key::Microphone, Key::Network] {
        if v(k) == Value::Ask {
            asks.push(say!("the {}", "{}", k.phrase()));
        }
    }
    if !asks.is_empty() {
        risk.push(say!("Will ask before it can use {}.", "Θα σας ρωτήσει πρώτα για: {}.", join(&asks)));
    }
    match v(Key::ControlledByHomer) {
        Value::Allow => {
            summary.push(either("Homer may use it", "Μπορεί να τη χρησιμοποιεί ο Όμηρος").into());
            risk.push(
                either(
                    "Homer can read this app's windows, press its buttons and type into it.",
                    "Ο Όμηρος μπορεί να διαβάζει τα παράθυρά της, να πατά τα κουμπιά της και να γράφει σε αυτήν.",
                )
                .into(),
            );
        }
        Value::Ask => risk.push(
            either("Homer will ask before using this app.", "Ο Όμηρος θα ρωτήσει πριν τη χρησιμοποιήσει.").into(),
        ),
        _ => {}
    }
    let loose: Vec<&str> = [
        (Key::ClipboardRead, either("read what you copy", "να διαβάσει ό,τι αντιγράφετε")),
        (Key::ScreenCapture, either("capture your screen", "να καταγράψει την οθόνη σας")),
    ]
    .into_iter()
    .filter(|(k, _)| v(*k) == Value::Unrestricted)
    .map(|(_, what)| what)
    .collect();
    if !loose.is_empty() {
        summary.push(
            either("Clipboard and screen (not restricted yet)", "Πρόχειρο και οθόνη (δεν περιορίζονται ακόμη)").into(),
        );
        risk.push(say!(
            "Not restricted yet: could {} (Iliada will restrict this).",
            "Δεν περιορίζεται ακόμη: θα μπορούσε {} (η Ιλιάδα θα το περιορίσει).",
            join(&loose)
        ));
    }
    if v(Key::Background) == Value::Unrestricted {
        risk.push(
            either(
                "Keeps running until you quit it, even with no window open.",
                "Συνεχίζει να τρέχει μέχρι να την κλείσετε, ακόμη και χωρίς ανοιχτό παράθυρο.",
            )
            .into(),
        );
    }
    let never: Vec<String> = Key::ALL
        .into_iter()
        .filter(|k| matches!(k.rule(), Rule::Never { .. }) && v(*k) == Value::Deny)
        .map(|k| k.phrase())
        .collect();
    if !never.is_empty() {
        risk.push(say!("Cannot use: {}.", "Δεν μπορεί να χρησιμοποιήσει: {}.", join(&never)));
    }
    if summary.is_empty() {
        summary.push(either("Only its own files", "Μόνο τα δικά της αρχεία").into());
    }

    // Worst case: what it could damage, and what it could leak.
    let mut clauses = Vec::new();
    if !rw.is_empty() {
        clauses.push(if in_greek() {
            let where_ = if rw.len() == 1 { "στον φάκελο" } else { "στους φακέλους" };
            format!("να διαγράψει ή να αλλάξει τα πάντα {where_} {}", join(&rw))
        } else {
            format!("delete or change everything in your {} folder{}", join(&rw), plural(rw.len()))
        });
    }
    if net {
        let mut sources: Vec<String> = Vec::new();
        let readable: Vec<&String> = rw.iter().chain(&ro).collect();
        if !readable.is_empty() {
            sources.push(say!("your {} files", "τα αρχεία σας ({})", join(&readable)));
        }
        if v(Key::Camera) == Value::Allow {
            sources.push(either("what your camera sees", "ό,τι βλέπει η κάμερά σας").into());
        }
        if v(Key::Microphone).grants() {
            sources.push(either("what your microphone hears", "ό,τι ακούει το μικρόφωνό σας").into());
        }
        if v(Key::ClipboardRead) == Value::Unrestricted {
            sources.push(either("what you copy", "ό,τι αντιγράφετε").into());
        }
        if v(Key::ScreenCapture) == Value::Unrestricted {
            sources.push(either("your screen", "την οθόνη σας").into());
        }
        if sources.is_empty() {
            sources.push(either("what you type into it", "ό,τι γράφετε σε αυτήν").into());
        }
        clauses.push(say!(
            "send {} to anyone on the internet",
            "να στείλει {} σε οποιονδήποτε στο διαδίκτυο",
            join(&sources)
        ));
    }
    let mut worst = if clauses.is_empty() {
        if ro.is_empty() {
            either(
                "It can only affect its own files: it has no internet and none of your folders.",
                "Επηρεάζει μόνο τα δικά της αρχεία: δεν έχει διαδίκτυο ούτε κάποιον φάκελό σας.",
            )
            .into()
        } else {
            say!(
                "It could read your {} files, but cannot change them or send them anywhere.",
                "Θα μπορούσε να διαβάσει τα αρχεία σας ({}), αλλά όχι να τα αλλάξει ή να τα στείλει κάπου.",
                join(&ro)
            )
        }
    } else {
        let mut s = say!("It could {}", "Θα μπορούσε {}", join(&clauses));
        if !net {
            s.push_str(either(
                ", but it cannot send anything anywhere (no internet)",
                ", αλλά δεν μπορεί να στείλει τίποτα πουθενά (δεν έχει διαδίκτυο)",
            ));
        }
        s.push('.');
        s
    };
    if !net && !loose.is_empty() {
        worst.push_str(&say!(
            " Not restricted yet: it could {}, though it has no internet to send anything out.",
            " Δεν περιορίζεται ακόμη: θα μπορούσε {}, αν και δεν έχει διαδίκτυο για να στείλει κάτι.",
            join(&loose)
        ));
    }
    r.worst_case = worst;
    r.summary = summary;
    r.risk = risk;
}

/// A folder's name inside a sentence: Greek puts it in quotes.
fn folder_shown(name: &str) -> String {
    say!("{name}", "«{name}»")
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn join<S: AsRef<str>>(items: &[S]) -> String {
    let items: Vec<&str> = items.iter().map(AsRef::as_ref).collect();
    match items.len() {
        0 => String::new(),
        1 => items[0].to_owned(),
        n => say!("{} and {}", "{} και {}", items[..n - 1].join(", "), items[n - 1]),
    }
}

// ---------------------------------------------------------------------------
// Installed programs

/// Where agora installs apps.
pub const APPLICATIONS: &str = "/Applications";

/// Apps the person put in their own micro-VM (Settings → Privacy → Extra
/// isolation): `~/.config/iliada/extra-isolation`, one id per line.
pub fn extra_isolation() -> Vec<String> {
    Policy::config_home()
        .and_then(|c| std::fs::read_to_string(c.join("iliada/extra-isolation")).ok())
        .map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// High security mode: every app in a micro-VM (`/etc/iliada/isolation.json`).
fn high_security() -> bool {
    std::fs::read_to_string("/etc/iliada/isolation.json")
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("high_security").and_then(serde_json::Value::as_bool))
        .unwrap_or(false)
}

/// How an installed bundle is isolated when it opens.
pub fn isolation_of(b: &Bundle, extra: &[String], high_security: bool) -> IsolationTier {
    if high_security || extra.iter().any(|a| a == b.info.id.as_str()) {
        IsolationTier::MicroVm
    } else {
        b.info.isolation
    }
}

/// Installed apps, as bundles with their facts.
pub fn installed_bundles() -> Vec<(Bundle, AppFacts)> {
    let (extra, high) = (extra_isolation(), high_security());
    let dir = env_path("ILIADA_APPLICATIONS").unwrap_or_else(|| APPLICATIONS.into());
    let mut out: Vec<(Bundle, AppFacts)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Bundle::open(e.path()).ok())
        .map(|b| {
            let f = AppFacts::from_bundle(&b, isolation_of(&b, &extra, high));
            (b, f)
        })
        .collect();
    out.sort_by_key(|(_, f)| f.name.to_lowercase());
    // Search extensions: keywords shared out among all of them.
    let candidates = out.iter().filter_map(|(b, _)| crate::search::candidate(b)).collect();
    let choices = crate::search::Choices::default_path().map(|p| crate::search::Choices::load(&p)).unwrap_or_default();
    for ext in crate::search::resolve(candidates, &choices) {
        if let Some((_, f)) = out.iter_mut().find(|(_, f)| f.id == ext.id) {
            f.search = Some(ext);
        }
    }
    out
}

/// Every program on this computer the permissions file describes:
/// sandboxed apps, then built-in programs and command-line tools.
pub fn installed_programs() -> Vec<AppFacts> {
    let mut apps: Vec<AppFacts> = installed_bundles().into_iter().map(|(_, f)| f).collect();
    apps.extend(unsandboxed_programs());
    apps
}

/// The names of `apps` as this session's language has them, where that is
/// not the name they go by in the permissions file: id → name.
pub fn shown_names(apps: &[AppFacts]) -> BTreeMap<String, String> {
    if !in_greek() {
        return BTreeMap::new();
    }
    names_in(apps, &entry_folders(std::env::var_os("HOME").map(PathBuf::from)), "Name[el]=")
}

/// Where apps' entries are: the person's own, those of apps from agora
/// (as `iliada-appd` writes them), and the system's.
fn entry_folders(home: Option<PathBuf>) -> Vec<PathBuf> {
    let own = home.map(|h| h.join(".local/share"));
    own.into_iter().chain(["/var/lib/iliada-desktop", "/run/current-system/sw/share"].map(PathBuf::from)).collect()
}

fn names_in(apps: &[AppFacts], dirs: &[PathBuf], field: &str) -> BTreeMap<String, String> {
    let name = |app: &AppFacts| {
        let entries = [crate::desktop_entry_id(&app.id), app.id.clone()];
        let files = dirs.iter().flat_map(|d| entries.iter().map(move |e| d.join(format!("applications/{e}.desktop"))));
        files.filter_map(|f| std::fs::read_to_string(f).ok()).find_map(|text| {
            let main = text.lines().take_while(|l| !l.starts_with("[Desktop Action"));
            main.filter_map(|l| l.strip_prefix(field)).next().map(|n| n.trim().to_owned())
        })
    };
    apps.iter().filter_map(|a| Some((a.id.clone(), name(a).filter(|n| !n.is_empty())?))).collect()
}

/// Find a program by id or name (any case).
pub fn find<'a>(apps: &'a [AppFacts], name: &str) -> Option<&'a AppFacts> {
    let n = name.trim().to_lowercase();
    let short = |s: &str| s.to_lowercase().replace(' ', "-");
    apps.iter()
        .find(|a| a.id == name)
        .or_else(|| apps.iter().find(|a| a.name.to_lowercase() == n || a.id.to_lowercase() == n))
        .or_else(|| apps.iter().find(|a| short(&a.name) == short(&n)))
        .or_else(|| apps.iter().find(|a| a.id.rsplit('.').next().is_some_and(|last| last.to_lowercase() == n)))
}

// ---------------------------------------------------------------------------
// Programs that are not sandboxed

/// Iliada's and the desktop's own programs, and command-line tools: they
/// run as the person, outside any sandbox. Listed so nothing is hidden.
pub fn unsandboxed_programs() -> Vec<AppFacts> {
    let mut out = Vec::new();
    for e in std::fs::read_dir("/run/current-system/sw/share/applications").into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "desktop") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let field = |k: &str| {
            text.lines()
                .skip_while(|l| l.trim() != "[Desktop Entry]")
                .take_while(|l| !l.starts_with("[Desktop Action"))
                .find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('=')).map(str::trim))
        };
        if field("NoDisplay") == Some("true") || field("Exec").is_some_and(|x| x.contains("iliada-run")) {
            continue;
        }
        let id = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let name = field("Name").unwrap_or(&id).to_owned();
        out.push(AppFacts::unsandboxed(&id, &name, Source::BuiltIn));
    }
    if let Ok(text) = std::fs::read_to_string("/etc/iliada/settings.toml")
        && let Ok(t) = text.parse::<toml::Table>()
        && let Some(pkgs) = t.get("tools").and_then(|t| t.get("packages")).and_then(|p| p.as_array())
    {
        for p in pkgs.iter().filter_map(|p| p.as_str()) {
            out.push(AppFacts::unsandboxed(&format!("package:{p}"), p, Source::Package));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gimp() -> AppFacts {
        AppFacts::from_declared(
            "org.gimp.GIMP",
            "GIMP",
            true,
            &[Capability::Files(FileScope::KnownDir(KnownDir::Pictures)), Capability::Camera, Capability::Sound],
        )
    }

    fn policy(dir: &Path, user: Option<&str>, system: Option<&str>) -> Policy {
        let u = dir.join("user.toml");
        let s = dir.join("system.toml");
        if let Some(t) = user {
            std::fs::write(&u, t).unwrap();
        }
        if let Some(t) = system {
            std::fs::write(&s, t).unwrap();
        }
        Policy::load_from(Some(u), s, None, Some(dir.join("home")), Some(dir.join("home/.config")))
    }

    /// On a Greek computer Chrome saved to a second folder, "Downloads", and
    /// Λήψεις stayed empty.
    #[test]
    fn a_folder_is_where_this_computers_language_has_it() {
        let t = tempfile::tempdir().unwrap();
        let (home, config) = (t.path().join("home"), t.path().join("config"));
        std::fs::create_dir_all(&config).unwrap();
        // As xdg-user-dirs writes it.
        let dirs = "# made by xdg-user-dirs\nXDG_DESKTOP_DIR=\"$HOME/Επιφάνεια εργασίας\"\nXDG_DOWNLOAD_DIR=\"$HOME/Λήψεις\"\nXDG_MUSIC_DIR=\"$HOME/Μουσική\"\nXDG_DOCUMENTS_DIR=\"$HOME/Έγγραφα\"\nXDG_PICTURES_DIR=\"$HOME/Εικόνες\"\nXDG_VIDEOS_DIR=\"$HOME/Βίντεο\"\n";
        std::fs::write(config.join("user-dirs.dirs"), dirs).unwrap();
        let greek = ["Έγγραφα", "Λήψεις", "Μουσική", "Εικόνες", "Βίντεο"];
        for (d, name) in KnownDir::ALL.into_iter().zip(greek) {
            assert_eq!(user_dir(&home, &config, d), Some(home.join(name)), "{}", d.name());
        }
        std::fs::remove_file(config.join("user-dirs.dirs")).unwrap();
        assert_eq!(user_dir(&home, &config, KnownDir::Downloads), Some(home.join("Downloads")));
    }

    /// Runs of Latin letters in Greek text, but for names that stay as they are.
    fn english_in(text: &str) -> Vec<String> {
        let kept = ["Projects", "Bluetooth", "USB", "D-Bus", "micro-VM", "git"];
        text.split(|c: char| !(c.is_ascii_alphabetic() || c == '-'))
            .filter(|w| w.len() > 1 && !kept.contains(w))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn a_greek_computer_says_permissions_in_greek() {
        lang::with(true, || {
            for key in Key::ALL {
                assert_eq!(english_in(&key.label()), [""; 0], "{key:?}");
                if let Rule::Never { why } | Rule::NotRestrictedYet { why } = key.rule() {
                    assert_eq!(english_in(why), [""; 0], "{key:?}");
                }
            }
            let all: BTreeMap<Key, String> = Key::ALL.iter().map(|k| (*k, String::new())).collect();
            let mut app = AppFacts::unsandboxed("x", "Εφαρμογή", Source::BuiltIn);
            let mut said = vec![Policy::preview(&app)];
            app.source = Source::Agora;
            app.isolation = Some(IsolationTier::Namespace);
            said.push(Policy::preview(&app));
            app.declared = all;
            said.push(Policy::preview(&app));
            // With everything allowed, by both ways an app is kept apart.
            let t = tempfile::tempdir().unwrap();
            let allowed = "[apps.x]\nnetwork = \"allow\"\nmicrophone = \"allow\"\nsound = \"allow\"\n";
            let p = policy(t.path(), Some(allowed), None);
            for tier in [IsolationTier::Namespace, IsolationTier::MicroVm] {
                app.isolation = Some(tier);
                let r = p.report(&app);
                let scope = r.capabilities[&Key::Network].scope.as_deref();
                assert_eq!(english_in(scope.expect("where the app may connect")), [""; 0]);
                said.push(r);
            }
            for r in said {
                for line in r.summary.iter().chain(&r.risk).chain([&r.worst_case]) {
                    assert_eq!(english_in(line), [""; 0], "{line}");
                }
                for e in r.capabilities.values() {
                    let note = e.note.as_deref().unwrap_or_default();
                    assert_eq!(english_in(note), [""; 0], "{note}");
                }
            }
        });
    }

    #[test]
    fn an_app_is_shown_by_its_greek_name() {
        let dir = tempfile::tempdir().unwrap();
        let entries = dir.path().join("applications");
        std::fs::create_dir(&entries).unwrap();
        let write = |file: &str, text: &str| std::fs::write(entries.join(file), text).unwrap();
        write("iliada-org.x.Calc.desktop", "[Desktop Entry]\nName=Calculator\nName[el]=Αριθμομηχανή\n");
        write("files.desktop", "[Desktop Entry]\nName=Files\n[Desktop Action new]\nName[el]=Νέο παράθυρο\n");
        let apps = ["org.x.Calc", "files", "gone"].map(|id| AppFacts::unsandboxed(id, id, Source::BuiltIn));
        let names = names_in(&apps, &[dir.path().to_owned()], "Name[el]=");
        assert_eq!(names, BTreeMap::from([("org.x.Calc".to_owned(), "Αριθμομηχανή".to_owned())]));
        // Apps from agora have theirs in a folder of their own.
        assert!(entry_folders(None).contains(&"/var/lib/iliada-desktop".into()));
    }

    #[test]
    fn a_value_not_understood_is_denied_in_any_language() {
        for greek in [false, true] {
            let read =
                lang::with(greek, || parse("[apps.x]\ncamera = \"perhaps\"\nlocation = \"allow\"\n", "f", Layer::User));
            assert_eq!(read.invalid, BTreeSet::from([("x".to_owned(), Key::Camera)]));
        }
    }

    #[test]
    fn the_file_is_the_same_whoever_writes_it() {
        let app = AppFacts::unsandboxed("x", "X", Source::BuiltIn);
        let dir = tempfile::tempdir().unwrap();
        let p = policy(dir.path(), None, None);
        let file = |greek| lang::with(greek, || p.render(std::slice::from_ref(&app)));
        assert_eq!(file(true), file(false));
    }

    #[test]
    fn an_app_that_writes_code_asks_for_projects_once() {
        let mut app = gimp();
        app.declared = BTreeMap::from([(Key::Developer, crate::DEVELOPER_PURPOSE.to_owned())]);
        let mut p = Policy::preview(&app);
        assert!(p.summary.iter().any(|s| s == "Projects (read-write)"), "{:?}", p.summary);
        assert!(p.worst_case.contains("your Projects folder"), "{}", p.worst_case);
        // Not given anything until the person says so.
        let dir = tempfile::tempdir().unwrap();
        p = policy(dir.path(), None, None).report(&app);
        assert_eq!(p.get(Key::Developer).value, Value::Ask);
        assert_eq!(p.asks, [Key::Developer]);
        // Apps that don't write code can't have it.
        assert_eq!(policy(dir.path(), None, None).report(&gimp()).get(Key::Developer).value, Value::NotRequested);
    }

    #[test]
    fn every_key_and_value_round_trips() {
        for k in Key::ALL {
            assert_eq!(Key::parse(k.name()), Some(k));
        }
        for v in [Value::Allow, Value::ReadOnly, Value::NotRequested, Value::Unrestricted] {
            assert_eq!(Value::parse(v.name()), Some(v));
        }
        assert_eq!(parse_choice(Key::Folder(KnownDir::Music), "on"), Some(Value::ReadWrite));
        assert_eq!(parse_choice(Key::Camera, "on"), Some(Value::Allow));
        assert_eq!(parse_choice(Key::Folder(KnownDir::Music), "ro"), Some(Value::ReadOnly));
    }

    #[test]
    fn defaults_follow_the_declaration() {
        let t = tempfile::tempdir().unwrap();
        let r = policy(t.path(), None, None).report(&gimp());
        assert_eq!(r.get(Key::Network).value, Value::Allow);
        assert_eq!(r.get(Key::Folder(KnownDir::Pictures)).value, Value::Ask);
        assert_eq!(r.get(Key::Folder(KnownDir::Documents)).value, Value::NotRequested);
        assert_eq!(r.get(Key::Camera).value, Value::Ask);
        assert_eq!(r.get(Key::ControlledByHomer).value, Value::Ask);
        assert!(r.get(Key::ControlledByHomer).changeable);
        assert_eq!(r.get(Key::Notifications).value, Value::Deny);
        assert_eq!(r.get(Key::ClipboardRead).value, Value::Unrestricted);
        assert!(!r.get(Key::ClipboardRead).enforced);
        // Sound allowed: the microphone is honestly not restricted.
        assert_eq!(r.get(Key::Microphone).value, Value::Unrestricted);
        assert!(r.asks.contains(&Key::Camera));
    }

    #[test]
    fn a_broken_file_denies_everything_decided_and_is_not_overwritten() {
        let t = tempfile::tempdir().unwrap();
        let broken = "[apps.\"org.gimp.GIMP\"\nnetwork = \"allow\"\n";
        let mut p = policy(t.path(), Some(broken), None);
        assert!(!p.readable());
        assert!(p.problems()[0].message.contains("every app is denied"), "{:?}", p.problems());
        let r = p.report(&gimp());
        for k in [Key::Network, Key::Camera, Key::Folder(KnownDir::Pictures), Key::Sound] {
            assert_eq!(r.get(k).value, Value::Deny, "{k}");
            assert_eq!(r.get(k).decided_by, DecidedBy::BrokenFile);
        }
        assert_eq!(r.get(Key::Microphone).value, Value::NotRequested);
        assert!(r.asks.is_empty(), "no prompts that would write over the file");
        assert!(p.save(&[gimp()]).is_err());
        assert!(p.set(&gimp(), Key::Camera, Value::Allow).is_err());
        assert!(p.edit(&[gimp()], |p| p.set(&gimp(), Key::Camera, Value::Allow)).is_err());
        assert_eq!(std::fs::read_to_string(t.path().join("user.toml")).unwrap(), broken);
        // Only a full reset starts over.
        p.edit(&[gimp()], |p| {
            p.reset(None);
            Ok(())
        })
        .unwrap();
        assert!(p.readable());
    }

    #[test]
    fn a_broken_system_file_denies_too() {
        let t = tempfile::tempdir().unwrap();
        let p = policy(t.path(), Some("[apps.\"org.gimp.GIMP\"]\nnetwork = \"allow\"\n"), Some("version = ["));
        assert_eq!(p.report(&gimp()).get(Key::Network).value, Value::Deny);
    }

    #[test]
    fn unknown_versions_wrong_types_and_bad_values_never_widen() {
        let t = tempfile::tempdir().unwrap();
        assert!(!policy(t.path(), Some("version = 99\n"), None).readable());
        assert!(!policy(t.path(), Some("apps = 3\n"), None).readable());
        assert!(!policy(t.path(), Some("[apps]\n\"org.gimp.GIMP\" = \"allow\"\n"), None).readable());
        let p = policy(
            t.path(),
            Some(
                "[apps.\"org.gimp.GIMP\"]\nnetwork = \"yes please\"\ncamera = \"read-write\"\nsound = 1\n\
                 \"clipboard.read\" = \"deny\"\nnotifications = \"allow\"\nteleport = \"allow\"\n",
            ),
            None,
        );
        assert!(p.readable());
        let r = p.report(&gimp());
        assert_eq!(r.get(Key::Network).value, Value::Deny);
        assert_eq!(r.get(Key::Camera).value, Value::Deny);
        assert_eq!(r.get(Key::Sound).value, Value::Deny);
        // It can't pretend to restrict what Iliada can't, or give what it never does.
        assert_eq!(r.get(Key::ClipboardRead).value, Value::Unrestricted);
        assert_eq!(r.get(Key::Notifications).value, Value::Deny);
        let msgs: Vec<String> = p.problems().iter().map(ToString::to_string).collect();
        assert_eq!(msgs.len(), 6, "{msgs:#?}");
        assert!(msgs.iter().any(|m| m.contains("teleport") && m.contains("grants nothing")));
        assert!(msgs.iter().any(|m| m.contains("clipboard.read") && m.contains("cannot restrict this yet")));
    }

    #[test]
    fn undeclared_capabilities_are_never_granted_even_if_written() {
        let t = tempfile::tempdir().unwrap();
        let mut p = policy(t.path(), Some("[apps.\"org.gimp.GIMP\"]\n\"files.documents\" = \"read-write\"\n"), None);
        let r = p.report(&gimp());
        assert_eq!(r.get(Key::Folder(KnownDir::Documents)).value, Value::NotRequested);
        assert!(p.set(&gimp(), Key::Folder(KnownDir::Documents), Value::ReadWrite).is_err());
        assert!(p.set(&gimp(), Key::ClipboardRead, Value::Deny).is_err());
        assert!(p.set(&gimp(), Key::Camera, Value::ReadOnly).is_err());
    }

    #[test]
    fn the_system_file_only_narrows() {
        let t = tempfile::tempdir().unwrap();
        let p = policy(
            t.path(),
            Some(
                "[apps.\"org.gimp.GIMP\"]\nnetwork = \"allow\"\n\"files.pictures\" = \"read-write\"\ncamera = \"allow\"\n",
            ),
            Some(
                "version = 1\n[all]\nnetwork = \"deny\"\ncamera = \"allow\"\n[apps.\"org.gimp.GIMP\"]\n\"files.pictures\" = \"read-only\"\n",
            ),
        );
        let r = p.report(&gimp());
        assert_eq!(r.get(Key::Network).value, Value::Deny);
        assert_eq!(r.get(Key::Network).decided_by, DecidedBy::System);
        assert_eq!(r.get(Key::Folder(KnownDir::Pictures)).value, Value::ReadOnly);
        // "allow" is not a limit: ignored, with a problem.
        assert_eq!(r.get(Key::Camera).value, Value::Allow);
        assert!(p.problems().iter().any(|x| x.message.contains("cannot be a limit")));
    }

    #[test]
    fn micro_vms_and_sound_are_reported_as_they_are() {
        let t = tempfile::tempdir().unwrap();
        let mut app = gimp();
        app.isolation = Some(IsolationTier::MicroVm);
        let p = policy(t.path(), Some("[apps.\"org.gimp.GIMP\"]\ncamera = \"allow\"\nsound = \"deny\"\n"), None);
        let r = p.report(&app);
        assert_eq!(r.get(Key::Camera).value, Value::Deny);
        assert_eq!(r.get(Key::Microphone).value, Value::NotRequested);
        assert_eq!(r.get(Key::OtherApps).value, Value::Deny, "passt keeps the VM off this computer's services");
        let r = p.report(&gimp());
        assert_eq!(r.get(Key::OtherApps).value, Value::Unrestricted, "a shared network reaches localhost");
    }

    #[test]
    fn homer_in_your_own_browsing_is_an_answer_of_its_own() {
        let t = tempfile::tempdir().unwrap();
        let mut chrome = gimp();
        assert!(chrome.own_browsing().is_none(), "not a browser");
        chrome.id = "org.debian.google-chrome-stable".into();
        let own = chrome.own_browsing().unwrap();
        assert_eq!(own.id, "browser:org.debian.google-chrome-stable");
        let mut p = policy(t.path(), None, None);
        p.set(&own, Key::ControlledByHomer, Value::Allow).unwrap();
        let answer = |p: &Policy, a: &AppFacts| p.report(a).get(Key::ControlledByHomer).setting;
        assert_eq!((answer(&p, &own), answer(&p, &chrome)), (Value::Allow, Value::Ask));
        let text = p.render(&[chrome]);
        assert!(text.contains("signed in as you") && !text.contains("not installed now"), "{text}");
        assert_eq!(parse(&text, "x", Layer::User).apps[&own.id][&Key::ControlledByHomer], Value::Allow);
    }

    #[test]
    fn render_then_parse_keeps_answers_and_explains_itself() {
        let t = tempfile::tempdir().unwrap();
        let mut p = policy(t.path(), None, None);
        p.set(&gimp(), Key::Folder(KnownDir::Pictures), Value::ReadOnly).unwrap();
        p.set(&gimp(), Key::Network, Value::Deny).unwrap();
        p.user.apps.entry("org.gone.App".into()).or_default().insert(Key::Camera, Value::Allow);
        let text = p.render(&[gimp(), AppFacts::unsandboxed("cosmic-term", "Terminal", Source::BuiltIn)]);
        assert!(text.starts_with("# What every app may use"));
        assert!(text.contains("\"files.pictures\""), "{text}");
        assert!(text.contains("NOT RESTRICTED YET"), "{text}");
        assert!(text.contains("worst_case = \"It could read your Pictures files"), "{text}");
        assert!(text.contains("not installed now"), "{text}");
        assert!(text.contains("all = \"unrestricted\""), "{text}");
        let back = parse(&text, "x", Layer::User);
        assert!(back.problems.is_empty(), "{:?}", back.problems);
        assert_eq!(back.apps["org.gimp.GIMP"][&Key::Folder(KnownDir::Pictures)], Value::ReadOnly);
        assert_eq!(back.apps["org.gimp.GIMP"][&Key::Network], Value::Deny);
        assert_eq!(back.apps["org.gone.App"][&Key::Camera], Value::Allow);
        assert_eq!(back.apps["org.gimp.GIMP"].get(&Key::Camera), Some(&Value::Ask));
    }

    #[test]
    fn search_extensions_are_listed_with_their_keyword_and_internet() {
        let t = tempfile::tempdir().unwrap();
        let mut p = policy(t.path(), None, None);
        let mut gh = AppFacts::from_declared("org.example.gh", "GitHub Search", true, &[]);
        gh.search = Some(crate::search::Extension {
            id: gh.id.clone(),
            title: "GitHub".into(),
            placeholder: None,
            keyword: "gh".into(),
            declared_keyword: "gh".into(),
            enabled: true,
            network: true,
            clashes_with: None,
            bundle: "/Applications/GitHub Search.app".into(),
        });
        let r = p.report(&gh);
        let s = r.search.clone().unwrap();
        assert!(s.active && s.internet, "{s:?}");
        assert!(r.summary.iter().any(|l| l.contains("after \"gh\" in Search")), "{:?}", r.summary);
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(json["search"]["keyword"], "gh");
        assert_eq!(json["search"]["internet"], true);
        // The person turns its internet off: the card and the file say so.
        p.set(&gh, Key::Network, Value::Deny).unwrap();
        assert!(!p.report(&gh).search.unwrap().internet);
        let text = p.render(std::slice::from_ref(&gh));
        assert!(text.contains("search_extension = \"gh\"  # a Search extension: it sees only what you type after \"gh \", with no internet"), "{text}");
        let back = parse(&text, "x", Layer::User);
        assert!(back.problems.is_empty(), "{:?}", back.problems);
        assert_eq!(back.apps["org.example.gh"][&Key::Network], Value::Deny);
        // Waiting for a keyword.
        gh.search.as_mut().unwrap().clashes_with = Some("Other".into());
        let r = p.report(&gh).search.unwrap();
        assert!(!r.active && r.sentence().contains("waiting for a new keyword"));
        // Apps that are not extensions have no search part.
        assert!(p.report(&gimp()).search.is_none());
    }

    #[test]
    fn worst_case_is_generated_from_what_is_granted() {
        let t = tempfile::tempdir().unwrap();
        let p = policy(t.path(), Some("[apps.\"org.gimp.GIMP\"]\n\"files.pictures\" = \"read-write\"\n"), None);
        let r = p.report(&gimp());
        assert!(r.worst_case.contains("delete or change everything in your Pictures folder"), "{}", r.worst_case);
        assert!(r.worst_case.contains("send your Pictures files"), "{}", r.worst_case);
        let p = policy(
            t.path(),
            Some(
                "[apps.\"org.gimp.GIMP\"]\n\"files.pictures\" = \"read-only\"\nnetwork = \"deny\"\nsound = \"deny\"\n",
            ),
            None,
        );
        let r = p.report(&gimp());
        assert_eq!(
            r.worst_case,
            "It could read your Pictures files, but cannot change them or send them anywhere. Not restricted yet: it could read what you copy and capture your screen, though it has no internet to send anything out."
        );
        let preview = Policy::preview(&gimp());
        assert_eq!(preview.get(Key::Camera).value, Value::Allow);
        assert!(preview.summary.contains(&"Pictures (read-write)".to_owned()));
    }

    #[test]
    fn edit_locks_rereads_and_writes() {
        let t = tempfile::tempdir().unwrap();
        let mut a = policy(t.path(), None, None);
        let mut b = policy(t.path(), None, None);
        a.edit(&[gimp()], |p| p.set(&gimp(), Key::Camera, Value::Allow)).unwrap();
        // b's view is stale, but its edit starts from the file.
        b.edit(&[gimp()], |p| p.set(&gimp(), Key::Network, Value::Deny)).unwrap();
        let c = policy(t.path(), None, None);
        assert_eq!(c.answer("org.gimp.GIMP", Key::Camera), Some(Value::Allow));
        assert_eq!(c.answer("org.gimp.GIMP", Key::Network), Some(Value::Deny));
    }

    #[test]
    fn old_answers_are_brought_over() {
        let t = tempfile::tempdir().unwrap();
        let old = t.path().join("old.toml");
        std::fs::write(&old, "[\"org.gimp.GIMP\"]\n\"files.pictures\" = \"allow\"\ncamera = \"deny\"\n").unwrap();
        let mut p = Policy::load_from(Some(t.path().join("new.toml")), t.path().join("sys"), Some(old), None, None);
        assert!(p.migrated);
        assert_eq!(p.answer("org.gimp.GIMP", Key::Folder(KnownDir::Pictures)), Some(Value::ReadWrite));
        assert_eq!(p.answer("org.gimp.GIMP", Key::Camera), Some(Value::Deny));
        p.save(&[gimp()]).unwrap();
        assert!(!p.migrated);
        assert!(t.path().join("new.toml").exists());
    }

    #[test]
    fn homer_control_is_in_the_permissions_file() {
        let t = tempfile::tempdir().unwrap();
        let p = policy(t.path(), None, None);
        assert!(p.homer_enabled());
        assert_eq!(p.screen_control(), Value::Ask);
        let r = p.report(&gimp());
        assert_eq!(r.get(Key::ControlledByHomer).value, Value::Ask);
        assert!(r.risk.iter().any(|l| l.contains("Homer will ask")), "{:?}", r.risk);

        let mut p = policy(
            t.path(),
            Some(
                "[homer]\ncontrol = true\nscreen = \"allow\"\n[apps.\"org.gimp.GIMP\"]\ncontrolled_by_homer = \"allow\"\n",
            ),
            None,
        );
        assert!(p.homer_enabled());
        assert_eq!(p.screen_control(), Value::Allow);
        assert!(p.set(&gimp(), Key::ControlledByHomer, Value::Deny).is_ok());
        p.set_homer_enabled(false);
        p.save(&[gimp()]).unwrap();
        let text = std::fs::read_to_string(t.path().join("user.toml")).unwrap();
        assert!(text.contains("[homer]"), "{text}");
        assert!(text.contains("control = false"), "{text}");
        assert!(text.contains("controlled_by_homer"), "{text}");
        let p = policy(t.path(), None, Some("[homer]\ncontrol = false\n"));
        assert!(!p.homer_enabled());
        assert!(p.homer_forced_off());
        let term = AppFacts::unsandboxed("cosmic-term", "Terminal", Source::BuiltIn);
        let mut p = policy(t.path(), None, None);
        assert!(p.set(&term, Key::ControlledByHomer, Value::Allow).is_ok());
        assert!(p.set(&term, Key::Network, Value::Deny).is_err());
        assert_eq!(p.report(&term).get(Key::ControlledByHomer).value, Value::Allow);
    }

    #[test]
    fn homer_reading_notifications_is_in_the_permissions_file() {
        let t = tempfile::tempdir().unwrap();
        let mut p = policy(t.path(), None, None);
        assert_eq!(p.homer_notifications(), Value::Ask);
        p.set_homer_notifications(Value::Allow);
        p.save(&[gimp()]).unwrap();
        let text = std::fs::read_to_string(t.path().join("user.toml")).unwrap();
        assert!(text.contains("notifications = \"allow\""), "{text}");
        let p = policy(t.path(), Some(text.as_str()), None);
        assert_eq!(p.homer_notifications(), Value::Allow);
        // Not tied to using other apps; the computer can only deny it.
        let p = policy(t.path(), Some(text.as_str()), Some("[homer]\ncontrol = false\n"));
        assert_eq!(p.homer_notifications(), Value::Allow);
        let p = policy(t.path(), Some(text.as_str()), Some("[homer]\nnotifications = \"deny\"\n"));
        assert_eq!(p.homer_notifications(), Value::Deny);
        let fresh = tempfile::tempdir().unwrap();
        let p = policy(fresh.path(), Some("[homer]\nnotifications = \"read-only\"\n"), None);
        assert_eq!(p.homer_notifications(), Value::Ask);
        assert!(!p.problems().is_empty());
    }
}
