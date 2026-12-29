//! The site that searches the web: one choice for Homer and for Search,
//! kept as one word in `~/.config/iliada/web-search`.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchEngine {
    #[default]
    DuckDuckGo,
    Google,
    Bing,
    Brave,
    Startpage,
    Ecosia,
}

impl SearchEngine {
    pub const ALL: [SearchEngine; 6] = [
        SearchEngine::DuckDuckGo,
        SearchEngine::Google,
        SearchEngine::Bing,
        SearchEngine::Brave,
        SearchEngine::Startpage,
        SearchEngine::Ecosia,
    ];

    pub fn id(self) -> &'static str {
        match self {
            SearchEngine::DuckDuckGo => "duckduckgo",
            SearchEngine::Google => "google",
            SearchEngine::Bing => "bing",
            SearchEngine::Brave => "brave",
            SearchEngine::Startpage => "startpage",
            SearchEngine::Ecosia => "ecosia",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SearchEngine::DuckDuckGo => "DuckDuckGo",
            SearchEngine::Google => "Google",
            SearchEngine::Bing => "Bing",
            SearchEngine::Brave => "Brave Search",
            SearchEngine::Startpage => "Startpage",
            SearchEngine::Ecosia => "Ecosia",
        }
    }

    /// By its id or name, however it is written ("Duck Duck Go").
    pub fn from_name(name: &str) -> Option<SearchEngine> {
        let bare = |s: &str| s.to_lowercase().replace([' ', '-', '.'], "");
        let name = bare(name);
        SearchEngine::ALL.into_iter().find(|e| name == e.id() || name == bare(e.name()))
    }

    /// The address that shows what it finds for `query`.
    pub fn address(self, query: &str) -> String {
        let mut url = String::from(match self {
            SearchEngine::DuckDuckGo => "https://duckduckgo.com/?q=",
            SearchEngine::Google => "https://www.google.com/search?q=",
            SearchEngine::Bing => "https://www.bing.com/search?q=",
            SearchEngine::Brave => "https://search.brave.com/search?q=",
            SearchEngine::Startpage => "https://www.startpage.com/do/search?q=",
            SearchEngine::Ecosia => "https://www.ecosia.org/search?q=",
        });
        for b in query.trim().bytes() {
            match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => url.push(b as char),
                b' ' => url.push('+'),
                _ => url.push_str(&format!("%{b:02X}")),
            }
        }
        url
    }

    /// The one this person chose.
    pub fn chosen() -> SearchEngine {
        file().map(|f| SearchEngine::read(&f)).unwrap_or_default()
    }

    /// Both Homer and Search use it from their next search on.
    pub fn choose(self) -> std::io::Result<()> {
        self.write(&file().ok_or_else(|| std::io::Error::other("HOME is not set"))?)
    }

    fn read(file: &Path) -> SearchEngine {
        std::fs::read_to_string(file).ok().and_then(|t| SearchEngine::from_name(t.trim())).unwrap_or_default()
    }

    fn write(self, file: &Path) -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let new = file.with_extension("new");
        std::fs::write(&new, format!("{}\n", self.id()))?;
        std::fs::rename(new, file)
    }
}

fn file() -> Option<PathBuf> {
    let set = |v: &str| std::env::var_os(v).filter(|v| !v.is_empty()).map(PathBuf::from);
    let config = set("XDG_CONFIG_HOME").or_else(|| Some(set("HOME")?.join(".config")))?;
    Some(config.join("iliada/web-search"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_is_kept_and_a_broken_one_is_the_default() {
        let dir = std::env::temp_dir().join(format!("iliada-web-search-{}", std::process::id()));
        let file = dir.join("iliada/web-search");
        assert_eq!(SearchEngine::read(&file), SearchEngine::DuckDuckGo);
        for e in SearchEngine::ALL {
            e.write(&file).unwrap();
            assert_eq!(SearchEngine::read(&file), e);
        }
        std::fs::write(&file, "altavista").unwrap();
        assert_eq!(SearchEngine::read(&file), SearchEngine::DuckDuckGo);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_and_addresses() {
        assert_eq!(SearchEngine::from_name("Duck Duck Go"), Some(SearchEngine::DuckDuckGo));
        assert_eq!(SearchEngine::from_name("brave search"), Some(SearchEngine::Brave));
        assert_eq!(SearchEngine::from_name("GOOGLE"), Some(SearchEngine::Google));
        assert_eq!(SearchEngine::from_name("firefox"), None);
        assert_eq!(SearchEngine::Google.address("a&b=c #1"), "https://www.google.com/search?q=a%26b%3Dc+%231");
        assert_eq!(SearchEngine::DuckDuckGo.address(" ώρα "), "https://duckduckgo.com/?q=%CF%8E%CF%81%CE%B1");
    }
}
