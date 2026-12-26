//! What people call an app when its name and description do not say it:
//! "browser" for Firefox ("Browse the web"), "word" for LibreOffice Writer.

/// By app id, in English and Greek. Greek without accents, as [`plain`]
/// leaves it. `google-chrome` comes from its maker, not from the catalog.
const EVERYDAY: &[(&str, &str)] = &[
    ("google-chrome", "browser web internet google περιηγητης ιντερνετ διαδικτυο"),
    ("org.debian.chromium", "browser web internet google chrome περιηγητης ιντερνετ διαδικτυο"),
    ("org.debian.firefox-esr", "browser web internet mozilla περιηγητης ιντερνετ διαδικτυο"),
    ("org.debian.thunderbird", "mail e-mail outlook gmail inbox ταχυδρομειο αλληλογραφια ημερολογιο"),
    ("org.debian.transmission-gtk", "bittorrent utorrent downloads ληψεις"),
    ("org.debian.libreoffice-writer", "word office docx text letter κειμενο εγγραφα γραμμα"),
    ("org.debian.libreoffice-calc", "excel office xlsx sheets spreadsheets υπολογιστικα φυλλα"),
    ("org.debian.libreoffice-impress", "powerpoint office pptx slides presentations παρουσιαση διαφανειες"),
    ("org.debian.libreoffice-math", "office maths μαθηματικα εξισωσεις"),
    ("org.debian.evince", "pdf acrobat reader εγγραφα"),
    ("org.debian.okular", "pdf acrobat reader ebook epub εγγραφα βιβλια"),
    ("org.debian.gimp", "photoshop photo editor paint pictures φωτογραφιες εικονες ζωγραφικη"),
    ("org.debian.inkscape", "illustrator svg logo design draw σχεδιο"),
    ("org.debian.loupe", "photos images gallery φωτογραφιες εικονες"),
    ("org.debian.vlc-bin", "movies films player songs dvd βιντεο μουσικη ταινιες"),
    ("org.debian.audacity", "sound recorder microphone podcast music ηχος ηχογραφηση μουσικη"),
    ("org.debian.file-roller", "unzip rar 7z tar compress συμπιεση"),
    ("org.debian.gnome-clocks", "alarm timer stopwatch ξυπνητηρι χρονομετρο ρολοι"),
    ("org.debian.gnome-mines", "minesweeper ναρκαλιευτης παιχνιδι"),
    ("org.debian.gnome-sudoku", "puzzle παιχνιδι γριφος"),
    ("org.debian.gnome-calculator", "maths sums αριθμομηχανη κομπιουτερακι"),
    ("com.bitwarden.bitwarden", "password manager login κωδικοι"),
];

/// What an app is for, where its maker's own line does not say it plainly.
const PLAIN: &[(&str, &str)] = &[
    ("org.debian.libreoffice-calc", "Make spreadsheets"),
    ("org.debian.libreoffice-impress", "Make presentations"),
    ("org.debian.libreoffice-math", "Write formulas and equations"),
    ("org.debian.inkscape", "Draw logos and illustrations"),
];

/// The line under an app's name in agora and in Search.
pub fn summary(id: &str, own: String) -> String {
    PLAIN.iter().find(|(app, _)| *app == id).map_or(own, |(_, plain)| (*plain).into())
}

/// Small letters, no Greek accents.
fn plain(text: &str) -> String {
    let bare = |c| match c {
        'ά' => 'α',
        'έ' => 'ε',
        'ή' => 'η',
        'ί' | 'ϊ' | 'ΐ' => 'ι',
        'ό' => 'ο',
        'ύ' | 'ϋ' | 'ΰ' => 'υ',
        'ώ' => 'ω',
        'ς' => 'σ',
        c => c,
    };
    text.to_lowercase().chars().map(bare).collect()
}

/// Whether people call the app `id` what was typed: every word typed starts
/// one of its everyday words. Fewer than three letters fit too much.
pub fn called(id: &str, typed: &str) -> bool {
    let typed = plain(typed.trim());
    typed.chars().count() > 2
        && EVERYDAY.iter().filter(|(app, _)| *app == id).any(|(_, words)| {
            let words = plain(words);
            typed.split_whitespace().all(|t| words.split_whitespace().any(|w| w.starts_with(t)))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(typed: &str) -> Vec<&str> {
        EVERYDAY.iter().map(|(id, _)| *id).filter(|id| called(id, typed)).collect()
    }

    #[test]
    fn every_app_says_plainly_what_it_is_for() {
        let own = "Spreadsheet program of the LibreOffice productivity suite";
        assert_eq!(summary("org.debian.libreoffice-calc", own.into()), "Make spreadsheets");
        assert_eq!(summary("org.debian.gimp", "Edit photos".into()), "Edit photos");
    }

    #[test]
    fn everyday_words_find_the_app() {
        let browsers = ["google-chrome", "org.debian.chromium", "org.debian.firefox-esr"];
        for typed in ["browser", "Web Browser", "brow", "περιηγητής", "Διαδίκτυο"] {
            assert_eq!(found(typed), browsers, "{typed}");
        }
        assert_eq!(found("word"), ["org.debian.libreoffice-writer"]);
        assert_eq!(found("Excel"), ["org.debian.libreoffice-calc"]);
        assert_eq!(found("photoshop"), ["org.debian.gimp"]);
        assert_eq!(found("ξυπνητήρι"), ["org.debian.gnome-clocks"]);
    }

    #[test]
    fn other_words_do_not() {
        for typed in ["", "  ", "we", "zebra", "word zebra"] {
            assert!(found(typed).is_empty(), "{typed}");
        }
    }
}
