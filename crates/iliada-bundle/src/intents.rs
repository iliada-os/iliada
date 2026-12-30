//! The actions an app declares for Homer: the format of
//! `Contents/Intents.toml` (docs/app-intents.md) and its rules. Homer reads
//! it from installed apps, and the app builder writes it from a recipe.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IntentsFile {
    /// The app the intents belong to (system files; a bundle's are its own).
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    /// Started with this, the app speaks MCP on its stdin and stdout
    /// (docs/app-intents.md): the arguments for a bundle's app, else the whole command.
    #[serde(default)]
    pub mcp: Option<Vec<String>>,
    #[serde(default, rename = "intent")]
    pub intents: Vec<IntentDef>,
}

impl IntentDef {
    /// The title in the session's language.
    pub fn shown(&self) -> &str {
        iliada_types::lang::either(&self.title, self.title_el.as_ref().unwrap_or(&self.title))
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IntentDef {
    /// Lower case, digits and `_`: `open_folder`.
    pub name: String,
    /// How it reads to the person: "Open a folder".
    pub title: String,
    /// The same in Greek.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_el: Option<String>,
    #[serde(default)]
    pub description: String,
    /// `send`, `submit`, `delete`, `purchase` or `post`: always shown to the
    /// person first, in Auto mode too.
    #[serde(default)]
    pub important: Option<String>,
    #[serde(default)]
    pub params: BTreeMap<String, Param>,
    /// Program and arguments (system intents) or the app's arguments
    /// (bundles); `{param}` stands for a parameter's value.
    #[serde(default)]
    pub run: Vec<String>,
    #[serde(default)]
    pub dbus: Option<DbusCall>,
    /// Wait for it to finish and pass its output back (otherwise it is
    /// started and left running, like opening a window).
    #[serde(default)]
    pub wait: bool,
    /// The file it makes: `"{folder}/{file.stem}.pdf"`. Homer looks whether
    /// it is there: an app that may not use a folder saves into its own
    /// private one, and says that all went well.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saves: Option<String>,
    /// It only looks (finds or lists something): done without asking, in
    /// Ask mode too.
    #[serde(default)]
    pub looks: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Param {
    /// `string`, `integer`, `boolean`, `path` (inside the home folder) or
    /// `enum` (one of `values`).
    #[serde(rename = "type", default = "string")]
    pub kind: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub values: Vec<String>,
}

fn string() -> String {
    "string".into()
}

/// A method on the session bus; arguments are strings.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DbusCall {
    pub service: String,
    pub path: String,
    pub interface: String,
    pub method: String,
    #[serde(default)]
    pub args: Vec<String>,
}

fn plain(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Checks one file's intents; the bad ones are left out (with why).
pub fn check(file: &IntentsFile, bundle: bool) -> (Vec<IntentDef>, Vec<String>) {
    let mut ok = Vec::new();
    let mut bad = Vec::new();
    for d in &file.intents {
        let placeholders: Vec<String> = d
            .run
            .iter()
            .chain(d.dbus.iter().flat_map(|c| c.args.iter()))
            .flat_map(|a| a.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(n, _)| n.to_owned())))
            .collect();
        let saves: Vec<&str> =
            d.saves.as_deref().map(|s| parts(s).filter_map(Part::value).collect()).unwrap_or_default();
        let why = if !plain(&d.name) {
            Some("its name must be lower case letters, digits and _".to_owned())
        } else if d.run.is_empty() == d.dbus.is_none() {
            Some("it needs exactly one of run or dbus".to_owned())
        } else if bundle && d.dbus.is_some() {
            Some("an app's own intents run in its sandbox: use run".to_owned())
        } else if d.looks && (bundle || d.important.is_some()) {
            Some("looks is for Iliada's own actions that change nothing: this one is asked about".to_owned())
        } else if d.saves.is_some() && (!d.wait || saves.is_empty()) {
            Some("saves is a path made of its parameters, and needs wait = true".to_owned())
        } else if let Some(p) = saves.iter().find(|p| {
            let (name, part) = p.split_once('.').map_or((**p, None), |(n, part)| (n, Some(part)));
            let kind = d.params.get(name).filter(|p| p.required).map(|p| p.kind.as_str());
            !matches!((kind, part), (Some("path"), None | Some("stem" | "folder")) | (Some("enum"), None))
        }) {
            Some(format!("saves: {{{p}}} is not a required path (or its .stem or .folder) or one of set values"))
        } else if let Some(p) = d.params.keys().find(|p| !plain(p)) {
            Some(format!("parameter {p:?} must be lower case letters, digits and _"))
        } else if let Some(p) = placeholders.iter().find(|p| !d.params.contains_key(*p)) {
            Some(format!("{{{p}}} is not one of its parameters"))
        } else if let Some((n, _)) = d.params.iter().find(|(_, p)| {
            !["string", "integer", "boolean", "path", "enum"].contains(&p.kind.as_str())
                || (p.kind == "enum" && p.values.is_empty())
        }) {
            Some(format!("parameter {n:?} has an unknown type (or an enum without values)"))
        } else if d.important.as_deref().is_some_and(|k| !["send", "submit", "delete", "purchase", "post"].contains(&k))
        {
            Some("important must be send, submit, delete, purchase or post".to_owned())
        } else {
            None
        };
        match why {
            None => ok.push(d.clone()),
            Some(w) => bad.push(format!("{}: {w}", d.name)),
        }
    }
    (ok, bad)
}

/// A piece of a template like `"{folder}/{file.stem}.pdf"`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part<'a> {
    Text(&'a str),
    Value(&'a str),
}

impl<'a> Part<'a> {
    fn value(self) -> Option<&'a str> {
        match self {
            Part::Value(v) => Some(v),
            Part::Text(_) => None,
        }
    }
}

pub fn parts(template: &str) -> impl Iterator<Item = Part<'_>> {
    template.split_inclusive('}').flat_map(|piece| match piece.strip_suffix('}').and_then(|p| p.split_once('{')) {
        Some((before, value)) => [Part::Text(before), Part::Value(value)],
        None => [Part::Text(piece), Part::Text("")],
    })
}

impl IntentsFile {
    /// What a recipe declares, checked: `None` when it declares nothing. A
    /// mistake stops the build; on a computer the action would be missing.
    pub fn for_bundle(intents: Vec<IntentDef>, mcp: Option<Vec<String>>) -> Result<Option<IntentsFile>, String> {
        if intents.is_empty() && mcp.is_none() {
            return Ok(None);
        }
        if mcp.as_ref().is_some_and(Vec::is_empty) {
            return Err("mcp: the arguments the app is started with".into());
        }
        let file = IntentsFile { app: None, name: None, mcp, intents };
        let (_, mut bad) = check(&file, true);
        for (i, d) in file.intents.iter().enumerate() {
            if file.intents[..i].iter().any(|o| o.name == d.name) {
                bad.push(format!("{}: there are two of them", d.name));
            }
        }
        if bad.is_empty() { Ok(Some(file)) } else { Err(bad.join("; ")) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PDF: &str = r#"
        mcp = ["--mcp"]
        [[intent]]
        name = "save_as_pdf"
        title = "Save as PDF"
        run = ["--convert-to", "pdf", "{file}"]
        wait = true
        [intent.params.file]
        type = "path"
        required = true
    "#;

    #[test]
    fn a_recipes_actions_come_back_as_written() {
        let read: IntentsFile = toml::from_str(PDF).unwrap();
        let file = IntentsFile::for_bundle(read.intents, read.mcp).unwrap().unwrap();
        let again: IntentsFile = toml::from_str(&toml::to_string(&file).unwrap()).unwrap();
        assert_eq!(format!("{again:?}"), format!("{file:?}"));
        assert_eq!(check(&again, true).0.len(), 1);
        assert!(again.intents[0].params["file"].required);
    }

    #[test]
    fn where_it_saves_is_made_of_its_parameters() {
        let of = |saves: &str| {
            let text = PDF.replace("wait = true", &format!("wait = true\nsaves = {saves:?}"));
            let f: IntentsFile = toml::from_str(&text).unwrap();
            IntentsFile::for_bundle(f.intents, f.mcp)
        };
        assert!(of("{file.folder}/{file.stem}.pdf").is_ok());
        for bad in ["{file.name}.pdf", "{folder}/a.pdf", "/tmp/a.pdf", ""] {
            assert!(of(bad).unwrap_err().contains("saves"), "{bad}");
        }
        let all: Vec<Part> = parts("{a}/{b.stem}.pdf").filter(|p| *p != Part::Text("")).collect();
        assert_eq!(all, [Part::Value("a"), Part::Text("/"), Part::Value("b.stem"), Part::Text(".pdf")]);
    }

    #[test]
    fn mistakes_stop_the_build() {
        let of = |text: &str| {
            let f: IntentsFile = toml::from_str(text).unwrap();
            IntentsFile::for_bundle(f.intents, f.mcp)
        };
        assert!(of("").unwrap().is_none());
        assert!(of("mcp = []").is_err());
        assert!(of(&PDF.replace("{file}", "{fil}")).unwrap_err().contains("not one of its parameters"));
        assert!(of(&PDF.replace("wait = true", "looks = true")).is_err(), "an app may not say it only looks");
        let twice = format!("{PDF}\n{}", PDF.replace("mcp = [\"--mcp\"]", ""));
        assert!(of(&twice).unwrap_err().contains("two of them"));
    }
}
