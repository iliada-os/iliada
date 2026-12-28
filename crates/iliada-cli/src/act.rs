//! `iliada do`: every action of Homer's from the command line, and
//! `iliada do` alone lists them. The answer is JSON. Plain words do as well
//! (`iliada do light mode`), and are answered in words.

use anyhow::{Context, Result, bail};
use iliada_assistant::quick::{self, Quick};
use iliada_assistant::tools::{self, Tool};
use iliada_store::Store;
use serde_json::{Map, Value};

/// Not here: what only the person may decide or send. Permissions have
/// `iliada permissions`, which checks; commands have the shell.
const NOT_HERE: [&str; 5] = ["set_permission", "allow_on_its_own", "send_email", "run_command", "read_notifications"];

fn actions() -> Vec<Tool> {
    tools::all().into_iter().filter(|t| !NOT_HERE.contains(&t.name)).collect()
}

pub fn list() {
    for t in actions() {
        let details: Vec<&str> =
            t.schema["properties"].as_object().into_iter().flatten().map(|(k, _)| k.as_str()).collect();
        println!("{}{}", t.name, details.iter().map(|d| format!(" {d}=…")).collect::<String>());
        println!("    {}", t.description.split(". ").next().unwrap_or_default().trim_end_matches('.'));
    }
}

/// `percent=40` as the action's schema types it.
fn input(tool: &Tool, details: &[String]) -> Result<Value> {
    let known = &tool.schema["properties"];
    let mut out = Map::new();
    for d in details {
        let (name, text) = d.split_once('=').with_context(|| format!("{d:?}: write it as name=value"))?;
        let value = match known[name]["type"].as_str() {
            None => bail!("{} has no detail called {name:?}", tool.name),
            Some("integer") => text.parse::<i64>().with_context(|| format!("{name} must be a whole number"))?.into(),
            Some("boolean") => match text {
                "true" | "yes" | "on" => true.into(),
                "false" | "no" | "off" => false.into(),
                _ => bail!("{name} must be true or false"),
            },
            Some("array") => text.split(',').map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>().into(),
            Some(_) => text.into(),
        };
        out.insert(name.to_owned(), value);
    }
    for need in tool.schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        anyhow::ensure!(out.contains_key(need), "{} needs {need}=…", tool.name);
    }
    Ok(Value::Object(out))
}

/// What was asked for.
#[derive(Debug, PartialEq)]
enum Asked {
    /// By name: `set_volume percent=40`.
    Named(&'static str, Value),
    /// In words Homer understands at once: `volume 40`, `open Files`.
    Words(String, Quick),
}

fn asked(action: &str, details: &[String]) -> Result<Asked> {
    let all = actions();
    let named = all.iter().find(|t| t.name == action || t.name.replace('_', "-") == action);
    // "open what=Files" names the detail, "open Files" is words.
    if named.is_none() || (!details.is_empty() && details.iter().all(|d| !d.contains('='))) {
        let words = std::iter::once(action).chain(details.iter().map(String::as_str)).collect::<Vec<_>>().join(" ");
        if let Some(q) = quick::parse(&words).filter(|q| all.iter().any(|t| t.name == q.tool)) {
            return Ok(Asked::Words(words, q));
        }
    }
    let tool = named.with_context(|| {
        format!("there is no action called {action:?}; `iliada do` lists them, and `iliada ask` asks Homer")
    })?;
    Ok(Asked::Named(tool.name, input(tool, details)?))
}

pub async fn run(store: &Store, action: &str, details: &[String]) -> Result<String> {
    match asked(action, details)? {
        Asked::Named(tool, input) => tools::run(store, tool, &input).await,
        Asked::Words(words, q) => {
            let out = tools::run(store, q.tool, &q.input).await?;
            Ok(quick::answer(&words, &q, &serde_json::from_str(&out).unwrap_or(Value::Null)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(action: &str, details: &[&str]) -> Result<Value> {
        let all = actions();
        let tool = all.iter().find(|t| t.name == action).context("no such action")?;
        input(tool, &details.iter().map(|d| (*d).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn details_get_the_types_the_action_wants() {
        assert_eq!(
            typed("set_volume", &["percent=40", "muted=no"]).unwrap(),
            serde_json::json!({ "percent": 40, "muted": false })
        );
        assert_eq!(typed("open", &["what=a=b"]).unwrap(), serde_json::json!({ "what": "a=b" }));
        assert_eq!(
            typed("add_tools", &["packages=vim, git"]).unwrap(),
            serde_json::json!({ "packages": ["vim", "git"] })
        );
        assert!(typed("set_volume", &["percent=loud"]).is_err());
        assert!(typed("set_volume", &["loudness=4"]).is_err());
        assert!(typed("open", &[]).is_err());
    }

    fn tool_for(line: &str) -> Option<(&'static str, bool)> {
        let mut words = line.split(' ').map(str::to_owned);
        let action = words.next().unwrap();
        match asked(&action, &words.collect::<Vec<_>>()).ok()? {
            Asked::Named(tool, _) => Some((tool, false)),
            Asked::Words(_, q) => Some((q.tool, true)),
        }
    }

    #[test]
    fn plain_words_do_as_well_as_names() {
        assert_eq!(tool_for("light mode"), Some(("set_appearance", true)));
        assert_eq!(tool_for("volume 30"), Some(("set_volume", true)));
        assert_eq!(tool_for("close files"), Some(("close_app", true)));
        assert_eq!(tool_for("search for 1+1=2"), Some(("web_search", true)));
        // An action's name with the detail named, or in words.
        assert_eq!(tool_for("open what=Files"), Some(("open", false)));
        assert_eq!(tool_for("open Files"), Some(("open", true)));
        assert_eq!(tool_for("set-volume percent=40"), Some(("set_volume", false)));
        assert_eq!(tool_for("get_status"), Some(("get_status", false)));
        // Not understood at once: say so, do nothing.
        assert_eq!(tool_for("open"), None);
        assert_eq!(tool_for("tidy up my photos"), None);
    }

    /// Homer may run commands: this must not be a way round what he has to
    /// ask the person for.
    #[test]
    fn what_only_the_person_decides_is_not_here() {
        for name in NOT_HERE {
            assert!(tools::all().iter().any(|t| t.name == name), "{name} exists");
            assert!(typed(name, &[]).is_err(), "{name}");
            assert!(asked(name, &[]).is_err(), "{name}");
        }
    }
}
