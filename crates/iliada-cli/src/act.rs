//! `iliada do`: every action of Homer's from the command line, and
//! `iliada do` alone lists them. The answer is JSON. Plain words do as well
//! (`iliada do light mode`), and are answered in words.

use anyhow::{Context, Result, bail};
use iliada_assistant::intents::{self, Intent};
use iliada_assistant::lookups;
use iliada_assistant::mcp;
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

/// What apps offer, but for what the person is always asked about first
/// (sending, deleting, paying): Homer may run commands too.
fn offered(all: Vec<Intent>) -> Vec<Intent> {
    all.into_iter().filter(|i| i.def.important.is_none()).collect()
}

/// An app's action as it is typed: `files_find`, `text_editor_append`.
fn typed(i: &Intent) -> String {
    let app: String =
        i.app_name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    format!("{app}_{}", i.def.name)
}

pub fn list() {
    let show = |name: &str, schema: &Value, about: &str| {
        let details: Vec<&str> =
            schema["properties"].as_object().into_iter().flatten().map(|(k, _)| k.as_str()).collect();
        println!("{name}{}", details.iter().map(|d| format!(" {d}=…")).collect::<String>());
        println!("    {}", about.split(". ").next().unwrap_or_default().trim_end_matches('.'));
    };
    for t in actions() {
        show(t.name, &t.schema, t.description);
    }
    for tool in mcp::definitions(&mcp::apps()) {
        let text = |k: &str| tool[k].as_str().unwrap_or_default();
        show(text("name"), &tool["input_schema"], text("description"));
    }
    let apps = offered(intents::load());
    for (i, tool) in apps.iter().zip(intents::definitions(&apps)) {
        show(&typed(i), &tool["input_schema"], &format!("{}: {}", i.app_name, i.def.title));
    }
}

/// `percent=40` as the action's schema types it.
fn input(action: &str, schema: &Value, details: &[String]) -> Result<Value> {
    let known = &schema["properties"];
    let mut out = Map::new();
    for d in details {
        let (name, text) = d.split_once('=').with_context(|| format!("{d:?}: write it as name=value"))?;
        let value = match known[name]["type"].as_str() {
            None => bail!("{action} has no detail called {name:?}"),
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
    for need in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        anyhow::ensure!(out.contains_key(need), "{action} needs {need}=…");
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
    /// Something an app offers: `files_find words=invoice`.
    App(usize, Value),
}

fn asked(action: &str, details: &[String], apps: &[Intent]) -> Result<Asked> {
    if let Some(n) = apps.iter().position(|i| typed(i) == action.replace('-', "_")) {
        // "to send feedback to the people who make Iliada": the name keeps its capital.
        let title = &apps[n].def.title;
        let title = title.chars().take(1).flat_map(char::to_lowercase).chain(title.chars().skip(1)).collect::<String>();
        anyhow::ensure!(apps[n].def.important.is_none(), "to {title}, ask Homer: he asks you first");
        let schema = &intents::definitions(&apps[n..=n])[0]["input_schema"];
        return Ok(Asked::App(n, input(action, schema, details)?));
    }
    let all = actions();
    let named = all.iter().find(|t| t.name == action || t.name.replace('_', "-") == action);
    // "open what=Files" names the detail, "open Files" is words.
    if named.is_none() || (!details.is_empty() && details.iter().all(|d| !d.contains('='))) {
        let words = std::iter::once(action).chain(details.iter().map(String::as_str)).collect::<Vec<_>>().join(" ");
        if let Some(q) =
            quick::parse(&words).filter(|q| lookups::is_one(q.tool) || all.iter().any(|t| t.name == q.tool))
        {
            return Ok(Asked::Words(words, q));
        }
    }
    let tool = named.with_context(|| {
        format!("there is no action called {action:?}; `iliada do` lists them, and `iliada ask` asks Homer")
    })?;
    Ok(Asked::Named(tool.name, input(tool.name, &tool.schema, details)?))
}

/// An app's own controls: `app-actions app=Notes`, and
/// `app-action app=Notes action=add details='{"text": "milk"}'`.
async fn own_controls(apps: mcp::Apps, tool: &str, details: &[String]) -> Result<String> {
    let all = mcp::definitions(&apps.all);
    let schema = all.iter().find(|t| t["name"] == tool).context("no app here has controls of its own")?;
    let step = apps.step(tool, &input(tool, &schema["input_schema"], details)?).await;
    let said = match step {
        Ok(step) if step.asks_always() => Err(anyhow::anyhow!("for this, ask Homer: he asks you first")),
        // As the app answered, like the other actions.
        Ok(step) => apps.output(&step).await,
        Err(e) => Err(e),
    };
    apps.close().await;
    said.map(|s| if s.is_empty() { "Done.".into() } else { s })
}

pub async fn run(store: &Store, action: &str, details: &[String]) -> Result<String> {
    let tool = action.replace('-', "_");
    if mcp::is_one(&tool) {
        return own_controls(mcp::Apps::new(mcp::apps()), &tool, details).await;
    }
    let apps = intents::load();
    match asked(action, details, &apps)? {
        // As the app answered: the notes for Homer are not for a person.
        Asked::App(n, input) => {
            let said = intents::output(&apps[n], &input).await?;
            Ok(if said.is_empty() { "Done.".into() } else { said })
        }
        Asked::Named(tool, input) => tools::run(store, tool, &input).await,
        Asked::Words(words, q) => {
            // In the language of the words, what went wrong too.
            let out = iliada_types::lang::within(quick::greek(&words), async {
                if lookups::is_one(q.tool) {
                    lookups::run(q.tool, &q.input).await
                } else {
                    tools::run(store, q.tool, &q.input).await
                }
            })
            .await?;
            Ok(quick::answer(&words, &q, &serde_json::from_str(&out).unwrap_or(Value::Null)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(action: &str, details: &[&str]) -> Result<Value> {
        let all = actions();
        let tool = all.iter().find(|t| t.name == action).context("no such action")?;
        input(tool.name, &tool.schema, &details.iter().map(|d| (*d).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn details_get_the_types_the_action_wants() {
        assert_eq!(
            with("set_volume", &["percent=40", "muted=no"]).unwrap(),
            serde_json::json!({ "percent": 40, "muted": false })
        );
        assert_eq!(with("open", &["what=a=b"]).unwrap(), serde_json::json!({ "what": "a=b" }));
        assert_eq!(
            with("add_tools", &["packages=vim, git"]).unwrap(),
            serde_json::json!({ "packages": ["vim", "git"] })
        );
        assert!(with("set_volume", &["percent=loud"]).is_err());
        assert!(with("set_volume", &["loudness=4"]).is_err());
        assert!(with("open", &[]).is_err());
    }

    fn tool_for(line: &str) -> Option<(&'static str, bool)> {
        let mut words = line.split(' ').map(str::to_owned);
        let action = words.next().unwrap();
        match asked(&action, &words.collect::<Vec<_>>(), &[]).ok()? {
            Asked::Named(tool, _) => Some((tool, false)),
            Asked::Words(_, q) => Some((q.tool, true)),
            Asked::App(..) => None,
        }
    }

    #[test]
    fn plain_words_do_as_well_as_names() {
        assert_eq!(tool_for("light mode"), Some(("set_appearance", true)));
        assert_eq!(tool_for("volume 30"), Some(("set_volume", true)));
        assert_eq!(tool_for("close files"), Some(("close_app", true)));
        assert_eq!(tool_for("search for 1+1=2"), Some(("search_in_browser", true)));
        // An action's name with the detail named, or in words.
        assert_eq!(tool_for("open what=Files"), Some(("open", false)));
        assert_eq!(tool_for("open Files"), Some(("open", true)));
        assert_eq!(tool_for("set-volume percent=40"), Some(("set_volume", false)));
        assert_eq!(tool_for("get_status"), Some(("get_status", false)));
        // Not understood at once: say so, do nothing.
        assert_eq!(tool_for("open"), None);
        assert_eq!(tool_for("tidy up my photos"), None);
    }

    #[test]
    fn what_apps_offer_goes_by_their_names() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../nix/intents");
        let apps = intents::load_from(&[dir], std::path::Path::new("/nonexistent"));
        let ask = |action: &str, details: &[&str]| {
            asked(action, &details.iter().map(|d| (*d).to_owned()).collect::<Vec<_>>(), &apps)
        };
        let Asked::App(n, input) = ask("files_find", &["words=invoice march"]).unwrap() else { panic!("an app's") };
        assert_eq!((apps[n].def.name.as_str(), &input["words"]), ("find", &"invoice march".into()));
        assert!(matches!(ask("text-editor-read", &["file=a.txt", "page=2"]), Ok(Asked::App(..))));
        assert!(ask("files_find", &[]).is_err(), "it needs words");
        assert!(offered(apps.clone()).iter().all(|i| i.def.name != "trash"), "not in the list");
        let why = ask("files_trash", &["file=a.txt"]).unwrap_err().to_string();
        assert!(why.contains("ask Homer"), "deleting is asked about: {why}");
    }

    /// A whole conversation with a program: here a shell script.
    #[tokio::test]
    async fn an_apps_own_controls_work_from_the_command_line() {
        let script = r#"
            read hello
            echo '{"jsonrpc":"2.0","id":1,"result":{"supportedVersions":["2026-07-28"]}}'
            read list
            echo '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"wipe"},{"name":"add","annotations":{"destructiveHint":false}}]}}'
            read call
            case $call in *'"text":"milk"'*) echo '{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"added milk"}]}}';; esac
            read end
        "#;
        let run = vec!["sh".into(), "-c".into(), script.to_owned()];
        let notes = mcp::App { id: "org.example.Notes".into(), name: "Notes".into(), run };
        let ask = async |tool: &str, details: &[&str]| {
            let details: Vec<_> = details.iter().map(|d| (*d).to_owned()).collect();
            own_controls(mcp::Apps::new(vec![notes.clone()]), tool, &details).await
        };
        assert!(ask("app_actions", &["app=Notes"]).await.unwrap().contains("wipe"));
        let done = ask("app_action", &["app=Notes", "action=add", r#"details={"text":"milk"}"#]).await;
        assert_eq!(done.unwrap(), "added milk");
        let why = ask("app_action", &["app=Notes", "action=wipe"]).await.unwrap_err().to_string();
        assert!(why.contains("asks you first"), "{why}");
        assert!(ask("app_action", &["app=Notes"]).await.is_err(), "it needs an action");
    }

    /// Homer may run commands: this must not be a way round what he has to
    /// ask the person for.
    #[test]
    fn what_only_the_person_decides_is_not_here() {
        for name in NOT_HERE {
            assert!(tools::all().iter().any(|t| t.name == name), "{name} exists");
            assert!(with(name, &[]).is_err(), "{name}");
            assert!(asked(name, &[], &[]).is_err(), "{name}");
        }
    }
}
