//! The wire protocol between the system service and its clients (the
//! `iliada` command, Settings, the Setup Assistant).
//!
//! One connection carries one request: the client writes a [`Request`] as a
//! JSON line; the service answers with [`Event`] lines and ends with exactly
//! one [`Event::Done`] or [`Event::Failed`]. Who is asking comes from the
//! socket's peer credentials, never from the request.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// Everything a settings screen shows. Anyone may ask.
    Status,
    /// Install command-line tools (nixpkgs attribute names) and apply.
    AddTools { packages: Vec<String> },
    /// Uninstall command-line tools and apply.
    RemoveTools { packages: Vec<String> },
    /// Install (on, starting at boot) or remove a system service and apply.
    SetService { name: String, on: bool },
    /// Start an installed service at boot, or not (`systemctl enable` /
    /// `disable`; enabling installs it). Apply.
    SetServiceBoot { name: String, boot: bool },
    /// Change the AI assistant's settings (no rebuild).
    SetAssistant { settings: AssistantSettings },
    /// Apply /etc/iliada as it is.
    Apply,
    /// The computer's language (one of `settings::LANGUAGES`, a locale such
    /// as `el_GR.UTF-8`) and apply. It shows after logging in again.
    SetLanguage { locale: String },
    /// Install missing Store apps from the app list and update the rest now.
    UpdateApps,
    /// Look for a new Iliada release (the answer is also in [`Status`]).
    CheckSystemUpdate,
    /// Download and apply the newest Iliada release.
    UpdateSystem,
    /// Take test updates (the newest work, between releases), or only
    /// releases. Nothing is installed until the next update.
    SetTestingUpdates { on: bool },
    /// Sign in to GitHub (device flow): emits [`Event::SignInCode`], then
    /// finishes when the user has approved the code in a browser.
    BackupSignIn,
    /// Back up to the private repository `iliada_<name>` (created if needed).
    BackupEnable { name: String },
    /// Back up now.
    BackupNow,
    /// The signed-in user's Iliada backups (repositories named `iliada_*`).
    BackupList,
    /// Restore apps and settings from a backup (`owner/iliada_name`), then
    /// keep backing up to it.
    Restore { repo: String },
    /// Stop backing up and forget the GitHub sign-in.
    BackupSignOut,
    /// Put a computer's apps and command-line tools in place (its
    /// `settings.toml` and `apps.toml`, kept by the person's Iliada account),
    /// apply them and install the apps.
    RestoreSettings { settings: String, apps: String },
    /// Set or remove one of the computer's limits on what apps may use
    /// (`/etc/iliada/permissions.toml`, ADR 0007). `app` is an app id or
    /// `all`; `limit` is `deny`, `read-only` (folders) or `None` to remove.
    SetPermissionLimit { app: String, capability: String, limit: Option<String> },
}

impl Request {
    /// Requests that only read; everything else needs an administrator.
    pub fn read_only(&self) -> bool {
        matches!(self, Request::Status)
    }

    /// Changes that need the administrator's password (as on a Mac): the
    /// polkit action that asks for it (nix/modules/system.nix declares them).
    /// Store app updates and Homer's settings don't ask.
    pub fn admin_action(&self) -> Option<&'static str> {
        Some(match self {
            Request::AddTools { .. } | Request::RemoveTools { .. } => "org.iliada.system.tools",
            Request::SetService { .. } | Request::SetServiceBoot { .. } => "org.iliada.system.services",
            Request::UpdateSystem | Request::SetTestingUpdates { .. } => "org.iliada.system.update",
            Request::Apply
            | Request::SetLanguage { .. }
            | Request::Restore { .. }
            | Request::RestoreSettings { .. }
            | Request::BackupEnable { .. }
            | Request::SetPermissionLimit { .. } => "org.iliada.system.configure",
            _ => return None,
        })
    }

    /// What the service is doing while it handles this request (shown to
    /// other clients as "busy").
    pub fn activity(&self) -> &'static str {
        match self {
            Request::Status | Request::BackupList | Request::CheckSystemUpdate => "",
            Request::AddTools { .. } => "Installing tools",
            Request::RemoveTools { .. } => "Removing tools",
            Request::SetService { .. } | Request::SetServiceBoot { .. } | Request::Apply => "Applying settings",
            Request::SetAssistant { .. } => "Saving assistant settings",
            Request::SetLanguage { .. } => "Changing the language",
            Request::UpdateApps => "Updating apps",
            Request::UpdateSystem => "Updating Iliada",
            Request::SetTestingUpdates { .. } => "Changing how Iliada updates",
            Request::BackupSignIn => "Signing in to GitHub",
            Request::BackupEnable { .. } | Request::BackupNow => "Backing up",
            Request::Restore { .. } => "Restoring a backup",
            Request::BackupSignOut => "Signing out",
            Request::RestoreSettings { .. } => "Bringing back your apps and tools",
            Request::SetPermissionLimit { .. } => "Changing what apps may use",
        }
    }
}

/// What the service is doing ([`Request::activity`]), in its language.
pub fn in_this_language(activity: &'static str) -> &'static str {
    let el = match activity {
        "Installing tools" => "Εγκατάσταση εργαλείων",
        "Removing tools" => "Αφαίρεση εργαλείων",
        "Applying settings" => "Εφαρμογή ρυθμίσεων",
        "Saving assistant settings" => "Αποθήκευση ρυθμίσεων του Ομήρου",
        "Changing the language" => "Αλλαγή γλώσσας",
        "Updating apps" => "Ενημέρωση εφαρμογών",
        "Updating Iliada" => "Ενημέρωση της Ιλιάδας",
        "Changing how Iliada updates" => "Αλλαγή του τρόπου ενημέρωσης",
        "Signing in to GitHub" => "Σύνδεση στο GitHub",
        "Backing up" => "Αντίγραφο ασφαλείας",
        "Restoring a backup" => "Επαναφορά αντιγράφου",
        "Signing out" => "Αποσύνδεση",
        "Bringing back your apps and tools" => "Επιστροφή εφαρμογών και εργαλείων",
        "Changing what apps may use" => "Αλλαγή αδειών εφαρμογών",
        _ => return iliada_types::lang::either("working", "άλλη εργασία"),
    };
    iliada_types::lang::either(activity, el)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// A line of progress (build output, git output…).
    Log {
        line: String,
    },
    /// Show this code and open the URL; the user approves it there.
    SignInCode {
        code: String,
        url: String,
    },
    Done {
        result: serde_json::Value,
    },
    Failed {
        error: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub version: String,
    pub hostname: String,
    /// The asking user may change settings.
    pub admin: bool,
    /// What the service is doing right now, if anything.
    pub busy: Option<String>,
    pub tools: Vec<String>,
    pub services: Vec<ServiceInfo>,
    pub backup: BackupInfo,
    pub system_update: UpdateInfo,
    #[serde(default)]
    pub assistant: AssistantSettings,
    /// The computer's language (a locale, `en_US.UTF-8`).
    #[serde(default = "default_language")]
    pub language: String,
}

fn default_language() -> String {
    crate::settings::DEFAULT_LANGUAGE.to_owned()
}

/// `[assistant]` in settings.toml. The API key is per user, never here (this
/// file is backed up).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssistantSettings {
    pub enabled: bool,
    pub mode: AssistantMode,
    /// A Claude model id (Anthropic), or an OpenRouter one ("vendor/model").
    pub model: String,
    /// It may also run commands as the user (a shell): anything they can do
    /// without an administrator's password.
    #[serde(default)]
    pub full_access: bool,
    /// Kinds of important actions (done in the person's name: sending a
    /// message, posting) it may take without asking in Auto mode. Empty:
    /// it always asks first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on_its_own: Vec<String>,
}

impl Default for AssistantSettings {
    fn default() -> Self {
        AssistantSettings {
            enabled: false,
            mode: AssistantMode::Ask,
            model: DEFAULT_MODEL.into(),
            full_access: false,
            on_its_own: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssistantMode {
    /// Every action is shown first and runs only if the user approves it.
    Ask,
    /// Actions run on their own.
    Auto,
}

pub const DEFAULT_MODEL: &str = "claude-opus-5-5";

/// Who serves a model: OpenRouter ids are "vendor/model".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Anthropic,
    OpenRouter,
}

impl Provider {
    pub fn of(model: &str) -> Provider {
        if model.contains('/') { Provider::OpenRouter } else { Provider::Anthropic }
    }
    pub fn name(self) -> &'static str {
        match self {
            Provider::Anthropic => "Anthropic",
            Provider::OpenRouter => "OpenRouter",
        }
    }
}

/// A model's name for people: "claude-opus-5-5" is "Claude Opus 5.5",
/// "deepseek/deepseek-v4-flash" is "DeepSeek V4 Flash".
pub fn model_name(id: &str) -> String {
    let id = id.rsplit('/').next().unwrap_or(id);
    let mut words: Vec<String> = Vec::new();
    let mut last_numeric = false;
    for part in id.split('-').filter(|p| !p.is_empty()) {
        let numeric = part.chars().all(|c| c.is_ascii_digit() || c == '.');
        match words.last_mut() {
            // "5-5" is version 5.5.
            Some(w) if numeric && last_numeric => {
                w.push('.');
                w.push_str(part);
            }
            _ => words.push(match part {
                "deepseek" => "DeepSeek".into(),
                "gpt" | "glm" => part.to_uppercase(),
                _ => {
                    let mut c = part.chars();
                    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
                }
            }),
        }
        last_numeric = numeric;
    }
    words.join(" ")
}

/// Models that make the fewest mistakes acting on their own. Auto mode works
/// with any model; Settings warns for the others.
pub const AUTO_MODELS: [&str; 3] = ["claude-fable-5-1", "claude-opus-5-5", "claude-sonnet-5-5"];

impl AssistantSettings {
    /// The mode that applies (the user's choice).
    pub fn effective_mode(&self) -> AssistantMode {
        self.mode
    }
    /// The model is among [`AUTO_MODELS`].
    pub fn recommended_for_auto(&self) -> bool {
        AUTO_MODELS.contains(&self.model.as_str())
    }
}
/// Older system services reported only on/off: an installed service started at boot.
fn starts_at_boot() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceInfo {
    pub name: String,
    pub description: String,
    /// Installed (on, or manual).
    pub on: bool,
    /// Started at every boot (an installed service that isn't is "manual").
    #[serde(default = "starts_at_boot")]
    pub boot: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupInfo {
    /// This system can back up to GitHub (a GitHub app is configured).
    pub available: bool,
    /// The signed-in GitHub account.
    pub account: Option<String>,
    /// `owner/iliada_name`.
    pub repo: Option<String>,
    /// Unix time of the last successful backup.
    pub last_backup: Option<u64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateInfo {
    /// The running Iliada release.
    pub current: String,
    /// Unix time of the last check, and the newest release seen then.
    pub last_check: Option<u64>,
    pub latest: Option<String>,
    pub last_error: Option<String>,
    /// This computer takes test updates (the newest work, between releases).
    #[serde(default)]
    pub testing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backup {
    /// `owner/iliada_name`.
    pub repo: String,
    /// The part after `iliada_`.
    pub name: String,
    /// When it was last pushed (as GitHub reports it, RFC 3339).
    pub updated: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_have_names_for_people() {
        assert_eq!(model_name("claude-opus-5-5"), "Claude Opus 5.5");
        assert_eq!(model_name("claude-fable-5-1"), "Claude Fable 5.1");
        assert_eq!(model_name("deepseek/deepseek-v4-flash"), "DeepSeek V4 Flash");
        assert_eq!(model_name("openai/gpt-5.1-mini"), "GPT 5.1 Mini");
    }

    #[test]
    fn every_job_has_a_greek_name() {
        // Every name `activity` gives, read from the code itself.
        let code = include_str!("protocol.rs");
        let body = code.split("pub fn activity").nth(1).unwrap().split("\n    }\n").next().unwrap();
        let names: Vec<&str> = body.split('"').skip(1).step_by(2).filter(|n| !n.is_empty()).collect();
        assert!(names.len() > 10, "{names:?}");
        iliada_types::lang::with(true, || {
            for name in names {
                let shown = in_this_language(name);
                assert!(shown != "άλλη εργασία" && !shown.starts_with(name), "{name}: {shown}");
            }
        });
        iliada_types::lang::with(false, || assert_eq!(in_this_language("Backing up"), "Backing up"));
    }

    #[test]
    fn wire_format_is_tagged_json() {
        let r = Request::SetService { name: "ssh".into(), on: true };
        let s = serde_json::to_string(&r).unwrap();
        assert_eq!(s, r#"{"op":"set_service","name":"ssh","on":true}"#);
        assert_eq!(serde_json::from_str::<Request>(&s).unwrap(), r);
        assert!(Request::Status.read_only());
        assert!(!Request::Apply.read_only());
        let e = Event::Log { line: "x".into() };
        assert_eq!(serde_json::to_string(&e).unwrap(), r#"{"event":"log","line":"x"}"#);
    }
}
