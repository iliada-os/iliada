//! `iliada do`: every action of Homer's from the command line, and
//! `iliada do` alone lists them. The answer is JSON.

use anyhow::{Context, Result, bail};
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

pub async fn run(store: &Store, action: &str, details: &[String]) -> Result<String> {
    let all = actions();
    let tool = all
        .iter()
        .find(|t| t.name == action || t.name.replace('_', "-") == action)
        .with_context(|| format!("there is no action called {action:?}; `iliada do` lists them"))?;
    tools::run(store, tool.name, &input(tool, details)?).await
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

    /// Homer may run commands: this must not be a way round what he has to
    /// ask the person for.
    #[test]
    fn what_only_the_person_decides_is_not_here() {
        for name in NOT_HERE {
            assert!(tools::all().iter().any(|t| t.name == name), "{name} exists");
            assert!(typed(name, &[]).is_err(), "{name}");
        }
    }
}
