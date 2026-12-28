//! Open windows (toplevels), as the compositor lists them, and the windows
//! that must never be shown to anyone but the person.
//!
//! Homer's hands (`iliada-control`) and Search (`iliada-searchd`) both read
//! window lists: from `lswt -j` (ext-foreign-toplevel-list), or straight
//! from the compositor. Both skip the same protected windows.

use serde_json::Value;

/// A window on the screen (from the compositor, so also windows that have
/// no accessibility).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toplevel {
    pub title: String,
    pub app_id: String,
    pub identifier: String,
}

/// The list in `lswt -j`'s output: either `{"toplevels": […]}` or a bare
/// array.
fn lswt_list(json_text: &str) -> Vec<Value> {
    let v: Value = serde_json::from_str(json_text).unwrap_or(Value::Null);
    let list = v.get("toplevels").cloned().unwrap_or(v);
    match list {
        Value::Array(a) => a,
        _ => Vec::new(),
    }
}

fn field(t: &Value, keys: &[&str]) -> String {
    keys.iter().find_map(|k| t.get(*k).and_then(Value::as_str)).unwrap_or_default().to_owned()
}

const APP_ID_KEYS: [&str; 3] = ["app-id", "app_id", "appid"];

/// `lswt -j`: tolerant of the field names lswt's versions use.
pub fn parse_lswt(json_text: &str) -> Vec<Toplevel> {
    lswt_list(json_text)
        .iter()
        .map(|t| Toplevel {
            title: field(t, &["title"]),
            app_id: field(t, &APP_ID_KEYS),
            identifier: field(t, &["identifier", "id"]),
        })
        .collect()
}

/// Windows that are never shown, listed or clicked through by anything
/// but the person: the prompts where the person decides (permissions, the
/// portal's consent, passwords) and Homer's own banner.
pub const PROTECTED_APP_IDS: [&str; 6] = [
    "org.iliada.Prompt",
    "iliada-prompt",
    "org.iliada.HomerBanner",
    "xdg-desktop-portal-cosmic",
    "com.system76.CosmicOsd",
    "cosmic-osd",
];

/// Whether windows of this app are protected.
pub fn is_protected(app_id: &str) -> bool {
    PROTECTED_APP_IDS.iter().any(|p| app_id.eq_ignore_ascii_case(p))
}

/// A window of `app`. Its id may be a whole one ("org.iliada.Calendar") or
/// only the name at its end, in either letter case.
pub fn window_of<'a>(tops: &'a [Toplevel], app: &str) -> Option<&'a Toplevel> {
    let short = |s: &str| s.rsplit('.').next().unwrap_or(s).to_ascii_lowercase();
    let exact = tops.iter().find(|t| !app.is_empty() && t.app_id.eq_ignore_ascii_case(app));
    exact.or_else(|| tops.iter().find(|t| !t.app_id.is_empty() && short(&t.app_id) == short(app)))
}

/// The first protected window open, if any.
pub fn protected_open(tops: &[Toplevel]) -> Option<&Toplevel> {
    tops.iter().find(|t| is_protected(&t.app_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lswt_output_in_either_shape() {
        let wrapped = r#"{"toplevels":[{"title":"Inbox","app-id":"firefox","identifier":"a1"}]}"#;
        let bare = r#"[{"title":"Inbox","app_id":"firefox","id":"a1"}]"#;
        let want = vec![Toplevel { title: "Inbox".into(), app_id: "firefox".into(), identifier: "a1".into() }];
        assert_eq!(parse_lswt(wrapped), want);
        assert_eq!(parse_lswt(bare), want);
        assert!(parse_lswt("not json").is_empty());
        assert!(parse_lswt(r#"{"toplevels":{}}"#).is_empty());
    }

    #[test]
    fn the_window_of_an_app() {
        let top = |app: &str| Toplevel { title: String::new(), app_id: app.into(), identifier: app.into() };
        let tops = [top(""), top("com.example.Calendar"), top("org.iliada.Calendar"), top("firefox")];
        let found = |app| window_of(&tops, app).map(|t| t.identifier.as_str());
        assert_eq!(found("org.iliada.Calendar"), Some("org.iliada.Calendar"), "not another app of that name");
        assert_eq!(found("org.mozilla.Firefox"), Some("firefox"));
        assert_eq!((found(""), found("org.iliada.Contacts")), (None, None));
    }

    #[test]
    fn protected_windows() {
        assert!(is_protected("org.iliada.Prompt") && is_protected("ORG.ILIADA.HOMERBANNER"));
        assert!(!is_protected("firefox") && !is_protected(""));
    }
}
