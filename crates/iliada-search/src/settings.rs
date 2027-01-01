//! Settings pages and quick actions, found by name or by what people call
//! them ("wifi", "night", "volume").

use std::path::{Path, PathBuf};

use crate::{Action, Hit, Kind};

/// A Settings page: its title, other words for it, its icon and the
/// `cosmic-settings` arguments that open it.
#[derive(Debug, Clone, Copy)]
pub struct Page {
    pub title: &'static str,
    pub words: &'static str,
    pub icon: &'static str,
    pub args: &'static [&'static str],
}

/// COSMIC's pages and Iliada's (one Settings app shows both).
pub const PAGES: &[Page] = &[
    Page {
        title: "Wi-Fi",
        words: "wifi wireless network internet",
        icon: "preferences-wireless-symbolic",
        args: &["wireless"],
    },
    Page {
        title: "Network",
        words: "ethernet wired internet proxy",
        icon: "preferences-wired-symbolic",
        args: &["network"],
    },
    Page { title: "VPN", words: "vpn wireguard openvpn", icon: "preferences-vpn-symbolic", args: &["vpn"] },
    Page {
        title: "Bluetooth",
        words: "bluetooth headphones devices",
        icon: "bluetooth-symbolic",
        args: &["bluetooth"],
    },
    Page {
        title: "Appearance",
        words: "theme dark light mode colors accent",
        icon: "preferences-appearance-symbolic",
        args: &["appearance"],
    },
    Page {
        title: "Wallpaper",
        words: "background picture desktop",
        icon: "preferences-desktop-wallpaper-symbolic",
        args: &["wallpaper"],
    },
    Page { title: "Dock", words: "dock taskbar", icon: "preferences-dock-symbolic", args: &["dock"] },
    Page { title: "Panel", words: "top bar panel", icon: "preferences-panel-symbolic", args: &["panel"] },
    Page {
        title: "Workspaces",
        words: "workspaces virtual desktops",
        icon: "preferences-workspaces-symbolic",
        args: &["workspaces"],
    },
    Page {
        title: "Window Management",
        words: "windows tiling focus",
        icon: "preferences-window-management-symbolic",
        args: &["window-management"],
    },
    Page {
        title: "Displays",
        words: "monitor screen resolution scale night light brightness",
        icon: "preferences-desktop-display-symbolic",
        args: &["displays"],
    },
    Page {
        title: "Sound",
        words: "audio volume speakers microphone output input",
        icon: "preferences-sound-symbolic",
        args: &["sound"],
    },
    Page {
        title: "Power & Battery",
        words: "battery power sleep suspend energy",
        icon: "preferences-power-and-battery-symbolic",
        args: &["power"],
    },
    Page {
        title: "Keyboard",
        words: "keyboard layout input language typing",
        icon: "input-keyboard-symbolic",
        args: &["keyboard"],
    },
    Page {
        title: "Keyboard Shortcuts",
        words: "shortcuts hotkeys keybindings keys",
        icon: "preferences-desktop-keyboard-shortcuts-symbolic",
        args: &["keyboard", "shortcuts"],
    },
    Page { title: "Mouse", words: "mouse pointer cursor speed", icon: "input-mouse-symbolic", args: &["mouse"] },
    Page {
        title: "Touchpad",
        words: "touchpad trackpad gestures scroll",
        icon: "input-touchpad-symbolic",
        args: &["touchpad"],
    },
    Page { title: "Users", words: "accounts users password login", icon: "system-users-symbolic", args: &["users"] },
    Page {
        title: "Date & Time",
        words: "clock time zone timezone date",
        icon: "preferences-system-time-symbolic",
        args: &["date-time"],
    },
    Page {
        title: "Region & Language",
        words: "language locale region formats",
        icon: "preferences-region-and-language-symbolic",
        args: &["region-language"],
    },
    Page {
        title: "Default Apps",
        words: "default applications browser open with",
        icon: "preferences-default-applications-symbolic",
        args: &["default-apps"],
    },
    Page {
        title: "Startup Apps",
        words: "startup login autostart",
        icon: "preferences-startup-applications-symbolic",
        args: &["startup-apps"],
    },
    Page {
        title: "Accessibility",
        words: "accessibility magnifier screen reader contrast",
        icon: "preferences-desktop-accessibility-symbolic",
        args: &["accessibility"],
    },
    Page {
        title: "Style",
        words: "style look mac classic windows cosmic theme dock taskbar icons icon colour color",
        icon: "preferences-appearance-symbolic",
        args: &["iliada", "style"],
    },
    Page {
        title: "Phone",
        words: "phone android iphone mobile pair clipboard kde connect",
        icon: "smartphone-symbolic",
        args: &["iliada", "phone"],
    },
    Page {
        title: "Printers",
        words: "printer printers printing print cups",
        icon: "printer-symbolic",
        args: &["iliada", "printers"],
    },
    Page {
        title: "Notifications",
        words: "notifications do not disturb banners alerts",
        icon: "preferences-system-notifications-symbolic",
        args: &["iliada", "notifications"],
    },
    Page {
        title: "Language",
        words: "language english greek ελληνικά translation",
        icon: "preferences-region-and-language-symbolic",
        args: &["iliada", "language"],
    },
    Page {
        title: "Iliada Account",
        words: "account sign in sync recovery key",
        icon: "avatar-default-symbolic",
        args: &["iliada", "account"],
    },
    Page {
        title: "Privacy",
        words: "privacy permissions camera microphone files location isolation",
        icon: "preferences-system-privacy-symbolic",
        args: &["iliada", "privacy"],
    },
    Page {
        title: "Homer Settings",
        words: "homer assistant ai model api key search engine google duckduckgo",
        icon: "org.iliada.Assistant",
        args: &["iliada", "homer"],
    },
    Page {
        title: "Updates",
        words: "updates upgrade version software update",
        icon: "software-update-available-symbolic",
        args: &["iliada", "updates"],
    },
    Page {
        title: "Backup",
        words: "backup restore github",
        icon: "drive-harddisk-symbolic",
        args: &["iliada", "backup"],
    },
    Page {
        title: "Services",
        words: "services printer printing scanner sharing ssh server daemons",
        icon: "network-server-symbolic",
        args: &["iliada", "services"],
    },
    Page {
        title: "Command-Line Tools",
        words: "tools terminal packages cli nix",
        icon: "utilities-terminal-symbolic",
        args: &["iliada", "tools"],
    },
    Page {
        title: "About This Computer",
        words: "about system version hardware memory disk storage space feedback bug problem report",
        icon: "help-about-symbolic",
        args: &["iliada", "about"],
    },
];

impl Page {
    /// Every page but the Iliada account, which Settings shows only while
    /// accounts are offered (as `iliada_account::offered` decides).
    pub fn shown(&self) -> bool {
        self.args != ["iliada", "account"] || account_offered()
    }

    pub fn hit(&self) -> Hit {
        let mut argv = vec!["cosmic-settings".to_owned()];
        argv.extend(self.args.iter().map(|a| (*a).to_owned()));
        // No subtitle: the row's label already says "Settings", translated.
        Hit::new(Kind::Setting, self.shown_title(), Action::Run(argv))
            .icon_name(self.icon)
            .key(format!("settings:{}", self.args.join("/")))
            .names(&[self.title, self.title_el()])
    }
}

/// A quick action.
#[derive(Debug, Clone, Copy)]
pub struct QuickAction {
    pub title: &'static str,
    pub words: &'static str,
    pub icon: &'static str,
    pub what: Quick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quick {
    Dark,
    Light,
    Command(&'static [&'static str]),
}

/// Restart, Shut Down and Log Out open COSMIC's own confirmation, so a
/// stray Enter never ends the session.
pub const ACTIONS: &[QuickAction] = &[
    QuickAction {
        title: "Dark Mode",
        words: "dark mode night theme appearance",
        icon: "weather-clear-night-symbolic",
        what: Quick::Dark,
    },
    QuickAction {
        title: "Light Mode",
        words: "light mode day theme appearance",
        icon: "weather-clear-symbolic",
        what: Quick::Light,
    },
    QuickAction {
        title: "Lock Screen",
        words: "lock screen away",
        icon: "system-lock-screen-symbolic",
        what: Quick::Command(&["loginctl", "lock-session"]),
    },
    QuickAction {
        title: "Sleep",
        words: "sleep suspend",
        icon: "weather-clear-night-symbolic",
        what: Quick::Command(&["systemctl", "suspend"]),
    },
    QuickAction {
        title: "Restart…",
        words: "restart reboot",
        icon: "system-reboot-symbolic",
        what: Quick::Command(&["cosmic-osd", "restart"]),
    },
    QuickAction {
        title: "Shut Down…",
        words: "shut down shutdown power off turn off",
        icon: "system-shutdown-symbolic",
        what: Quick::Command(&["cosmic-osd", "shutdown"]),
    },
    QuickAction {
        title: "Log Out…",
        words: "log out logout sign out",
        icon: "system-log-out-symbolic",
        what: Quick::Command(&["cosmic-osd", "log-out"]),
    },
    QuickAction {
        title: "Mute / Unmute",
        words: "mute unmute sound silence volume",
        icon: "audio-volume-muted-symbolic",
        what: Quick::Command(&["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
    },
    QuickAction {
        title: "Turn Wi-Fi Off",
        words: "wifi off disable wireless airplane",
        icon: "network-wireless-disabled-symbolic",
        what: Quick::Command(&["nmcli", "radio", "wifi", "off"]),
    },
    QuickAction {
        title: "Turn Wi-Fi On",
        words: "wifi on enable wireless",
        icon: "network-wireless-symbolic",
        what: Quick::Command(&["nmcli", "radio", "wifi", "on"]),
    },
    QuickAction {
        title: "Take a Screenshot",
        words: "screenshot screen capture printscreen",
        icon: "camera-photo-symbolic",
        what: Quick::Command(&["iliada-screenshot", "--choose"]),
    },
    QuickAction {
        title: "Trash",
        words: "trash bin recycle deleted files",
        icon: "user-trash-symbolic",
        what: Quick::Command(&["cosmic-files", "--trash"]),
    },
    QuickAction {
        title: "Check for Updates",
        words: "update upgrade check",
        icon: "software-update-available-symbolic",
        what: Quick::Command(&["cosmic-settings", "iliada", "updates"]),
    },
];

impl QuickAction {
    /// Whether it makes sense on this computer now: Turn Wi-Fi Off only
    /// while Wi-Fi is on, Turn Wi-Fi On only while it is off, and neither
    /// without Wi-Fi.
    pub fn applies(&self) -> bool {
        match self.what {
            Quick::Command(["nmcli", "radio", "wifi", turn]) => {
                wifi_on(Path::new("/sys/class/net"), Path::new("/sys/class/rfkill"))
                    .is_some_and(|on| on == (*turn == "off"))
            }
            _ => true,
        }
    }

    pub fn hit(&self) -> Hit {
        let action = match self.what {
            Quick::Dark => Action::Appearance(true),
            Quick::Light => Action::Appearance(false),
            Quick::Command(argv) => Action::Run(argv.iter().map(|a| (*a).to_owned()).collect()),
        };
        Hit::new(Kind::Action, self.shown_title(), action).icon_name(self.icon).key(format!("action:{}", self.title))
    }
}

/// Wi-Fi on this computer: `None` without a Wi-Fi device, else whether it
/// is on. NetworkManager takes the device down when Wi-Fi is turned off, and
/// a Wi-Fi switch or key blocks it (rfkill).
fn wifi_on(net: &Path, rfkill: &Path) -> Option<bool> {
    let read = |p: PathBuf| std::fs::read_to_string(p).map(|s| s.trim().to_owned()).unwrap_or_default();
    let devices: Vec<PathBuf> = std::fs::read_dir(net)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|d| d.join("wireless").is_dir() || d.join("phy80211").exists())
        .collect();
    if devices.is_empty() {
        return None;
    }
    let blocked = std::fs::read_dir(rfkill)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .any(|r| read(r.join("type")) == "wlan" && (read(r.join("soft")) == "1" || read(r.join("hard")) == "1"));
    let up = devices.iter().any(|d| {
        let flags = read(d.join("flags"));
        u32::from_str_radix(flags.trim_start_matches("0x"), 16).is_ok_and(|f| f & 1 == 1)
    });
    Some(up && !blocked)
}

fn account_offered() -> bool {
    if std::env::var("ILIADA_ACCOUNT_SERVER").is_ok_and(|s| !s.trim().is_empty()) {
        return true;
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")));
    config.is_some_and(|c| c.join("iliada/account.json").exists())
}

impl Page {
    /// The title Search shows: Greek on a Greek system.
    pub fn shown_title(&self) -> &'static str {
        if crate::greek() { self.title_el() } else { self.title }
    }

    pub fn title_el(&self) -> &'static str {
        let t = greek_page(self.title).0;
        if t.is_empty() { self.title } else { t }
    }

    pub fn words_el(&self) -> &'static str {
        greek_page(self.title).1
    }
}

impl QuickAction {
    pub fn shown_title(&self) -> &'static str {
        if crate::greek() { self.title_el() } else { self.title }
    }

    pub fn title_el(&self) -> &'static str {
        let t = greek_action(self.title).0;
        if t.is_empty() { self.title } else { t }
    }

    pub fn words_el(&self) -> &'static str {
        greek_action(self.title).1
    }
}

fn greek_page(title: &str) -> (&'static str, &'static str) {
    match title {
        "Wi-Fi" => ("Wi-Fi", "wifi ασύρματο δίκτυο διαδίκτυο"),
        "Network" => ("Δίκτυο", "δίκτυο ethernet καλώδιο διαδίκτυο"),
        "VPN" => ("VPN", "vpn"),
        "Bluetooth" => ("Μπλουτούθ", "bluetooth μπλουτούθ ακουστικά συσκευές"),
        "Appearance" => ("Εμφάνιση", "εμφάνιση θέμα σκούρο ανοιχτό χρώματα"),
        "Wallpaper" => ("Ταπετσαρία", "ταπετσαρία φόντο εικόνα επιφάνεια"),
        "Dock" => ("Μπάρα εφαρμογών", "dock μπάρα γραμμή εφαρμογών"),
        "Panel" => ("Γραμμή συστήματος", "γραμμή συστήματος πάνω μπάρα"),
        "Workspaces" => ("Χώροι εργασίας", "χώροι εργασίας εικονικές επιφάνειες"),
        "Window Management" => ("Διαχείριση παραθύρων", "παράθυρα παράθεση εστίαση"),
        "Displays" => ("Οθόνες", "οθόνη ανάλυση κλίμακα φωτεινότητα νυχτερινό"),
        "Sound" => ("Ήχος", "ήχος ένταση ηχεία μικρόφωνο"),
        "Power & Battery" => ("Ενέργεια και μπαταρία", "μπαταρία ενέργεια ύπνος αναστολή"),
        "Keyboard" => ("Πληκτρολόγιο", "πληκτρολόγιο διάταξη γλώσσα πληκτρολόγηση"),
        "Keyboard Shortcuts" => ("Συντομεύσεις πληκτρολογίου", "συντομεύσεις πλήκτρα"),
        "Mouse" => ("Ποντίκι", "ποντίκι δείκτης ταχύτητα"),
        "Touchpad" => ("Επιφάνεια αφής", "επιφάνεια αφής χειρονομίες κύλιση"),
        "Users" => ("Χρήστες", "χρήστες λογαριασμοί κωδικός σύνδεση"),
        "Date & Time" => ("Ημερομηνία και ώρα", "ώρα ρολόι ζώνη ημερομηνία"),
        "Region & Language" => ("Περιοχή και γλώσσα", "γλώσσα περιοχή μορφές"),
        "Default Apps" => ("Προεπιλεγμένες εφαρμογές", "προεπιλογή εφαρμογές περιηγητής"),
        "Startup Apps" => ("Εφαρμογές εκκίνησης", "εκκίνηση σύνδεση αυτόματη"),
        "Accessibility" => ("Προσβασιμότητα", "προσβασιμότητα μεγέθυνση ανάγνωση αντίθεση"),
        "Style" => ("Στυλ", "στυλ εμφάνιση mac κλασικό dock"),
        "Printers" => ("Εκτυπωτές", "εκτυπωτής εκτυπωτές εκτύπωση εκτυπώσεις"),
        "Phone" => ("Τηλέφωνο", "τηλέφωνο android iphone σύζευξη πρόχειρο"),
        "Notifications" => ("Ειδοποιήσεις", "ειδοποιήσεις μην ενοχλείτε"),
        "Language" => ("Γλώσσα", "γλώσσα ελληνικά αγγλικά μετάφραση"),
        "Iliada Account" => ("Λογαριασμός Ιλιάδας", "λογαριασμός σύνδεση συγχρονισμός"),
        "Privacy" => ("Απόρρητο", "απόρρητο άδειες κάμερα μικρόφωνο αρχεία"),
        "Homer Settings" => ("Ρυθμίσεις του Ομήρου", "όμηρος βοηθός μοντέλο κλειδί μηχανή αναζήτησης google"),
        "Updates" => ("Ενημερώσεις", "ενημερώσεις έκδοση αναβάθμιση"),
        "Backup" => ("Αντίγραφα ασφαλείας", "αντίγραφα ασφαλείας επαναφορά github"),
        "Services" => ("Υπηρεσίες", "υπηρεσίες εκτυπωτής εκτύπωση σαρωτής ssh διακομιστής"),
        "Command-Line Tools" => ("Εργαλεία γραμμής εντολών", "εργαλεία τερματικό πακέτα"),
        "About This Computer" => (
            "Σχετικά με αυτόν τον υπολογιστή",
            "σχετικά σύστημα έκδοση υλικό μνήμη δίσκος χώρος σχόλια πρόβλημα σφάλμα αναφορά",
        ),
        _ => ("", ""),
    }
}

fn greek_action(title: &str) -> (&'static str, &'static str) {
    match title {
        "Dark Mode" => ("Σκούρο θέμα", "σκούρο θέμα νύχτα εμφάνιση"),
        "Light Mode" => ("Ανοιχτό θέμα", "ανοιχτό θέμα μέρα εμφάνιση"),
        "Lock Screen" => ("Κλείδωμα οθόνης", "κλείδωμα οθόνη"),
        "Sleep" => ("Αναστολή", "αναστολή ύπνος"),
        "Restart…" => ("Επανεκκίνηση…", "επανεκκίνηση"),
        "Shut Down…" => ("Τερματισμός…", "τερματισμός σβήσιμο"),
        "Log Out…" => ("Αποσύνδεση…", "αποσύνδεση"),
        "Mute / Unmute" => ("Σίγαση", "σίγαση ήχος ένταση"),
        "Turn Wi-Fi Off" => ("Απενεργοποίηση Wi-Fi", "wifi απενεργοποίηση ασύρματο"),
        "Turn Wi-Fi On" => ("Ενεργοποίηση Wi-Fi", "wifi ενεργοποίηση ασύρματο"),
        "Take a Screenshot" => ("Στιγμιότυπο οθόνης", "στιγμιότυπο οθόνη"),
        "Trash" => ("Απορρίμματα", "κάδος απορρίμματα ανακύκλωση διαγραμμένα"),
        "Check for Updates" => ("Έλεγχος για ενημερώσεις", "ενημέρωση έλεγχος"),
        _ => ("", ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_actions_follow_the_wifi() {
        let dir = tempfile::tempdir().unwrap();
        let (net, rfkill) = (dir.path().join("net"), dir.path().join("rfkill"));
        let dev = |name: &str, wireless: bool, flags: &str| {
            let d = net.join(name);
            std::fs::create_dir_all(&d).unwrap();
            if wireless {
                std::fs::create_dir_all(d.join("wireless")).unwrap();
            }
            std::fs::write(d.join("flags"), format!("{flags}\n")).unwrap();
        };
        // A wired computer: no Wi-Fi to turn on or off.
        dev("eno1", false, "0x1003");
        assert_eq!(wifi_on(&net, &rfkill), None);
        // Wi-Fi turned off: the device is down.
        dev("wlan0", true, "0x1002");
        assert_eq!(wifi_on(&net, &rfkill), Some(false));
        // On (up, even before it joins a network).
        dev("wlan0", true, "0x1003");
        assert_eq!(wifi_on(&net, &rfkill), Some(true));
        // A Wi-Fi switch or key blocks it.
        let r = rfkill.join("rfkill0");
        std::fs::create_dir_all(&r).unwrap();
        for (f, v) in [("type", "wlan"), ("soft", "1"), ("hard", "0")] {
            std::fs::write(r.join(f), format!("{v}\n")).unwrap();
        }
        assert_eq!(wifi_on(&net, &rfkill), Some(false));
        // Other actions always apply.
        assert!(ACTIONS.iter().filter(|a| !a.title.contains("Wi-Fi")).all(QuickAction::applies));
    }

    #[test]
    fn pages_open_settings() {
        let h = PAGES.iter().find(|p| p.title == "Homer Settings").unwrap().hit();
        assert_eq!(h.action, Action::Run(vec!["cosmic-settings".into(), "iliada".into(), "homer".into()]));
        assert_eq!(h.key, "settings:iliada/homer");
    }

    #[test]
    fn actions() {
        assert_eq!(ACTIONS[0].hit().action, Action::Appearance(true));
        assert!(ACTIONS.iter().all(|a| !a.words.is_empty()));
    }
}
