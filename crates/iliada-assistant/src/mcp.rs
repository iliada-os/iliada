//! Apps that bring their own controls for Homer, over the Model Context
//! Protocol (MCP). An app with `mcp = ["--mcp"]` in its `Intents.toml` is
//! started with those arguments, inside its sandbox, and is asked on its
//! stdin and stdout what it can do (docs/app-intents.md, ADR 0012).
//!
//! The model gets two tools, however many apps there are: `app_actions`
//! (what can this app do?) and `app_action` (do it). So no app runs before
//! it is needed, and an app's words reach the model only as information.
//!
//! Both kinds of server are spoken to: version 2026-07-28, where every
//! request says who asks, and the older ones, which begin with `initialize`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};

use crate::intents;

const LIST: &str = "app_actions";
const DO: &str = "app_action";

const VERSION: &str = "2026-07-28";
/// The older ones that list and call tools the same way.
const OLDER: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// The most an app may say at once, in bytes.
const MESSAGE: u64 = 4 << 20;
/// The most actions that are looked at.
const ACTIONS: usize = 200;
/// The most of an app's answer that is used, in characters.
const ANSWER: usize = 16_000;
/// The most of the list of actions that is used, in characters.
const LISTED: usize = 40_000;

const TO_START: Duration = Duration::from_secs(10);
const TO_LIST: Duration = Duration::from_secs(20);
const TO_ACT: Duration = Duration::from_secs(120);

/// An app with its own controls.
#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    /// Program and arguments.
    pub run: Vec<String>,
}

/// The apps on this computer that have their own controls.
pub fn apps() -> Vec<App> {
    apps_in(&intents::system_dirs(), Path::new("/Applications"))
}

pub fn apps_in(system: &[PathBuf], applications: &Path) -> Vec<App> {
    let mut out: Vec<App> = Vec::new();
    for f in intents::files_in(system, applications) {
        let Some(args) = f.file.mcp.filter(|a| !a.is_empty()) else { continue };
        let run = match &f.bundle {
            // In the app's own sandbox.
            Some(b) => ["iliada-run".into(), b.display().to_string(), "--".into()].into_iter().chain(args).collect(),
            None => args,
        };
        // Two apps of one name are told apart by their ids.
        let same = out.iter().any(|a| a.name.eq_ignore_ascii_case(&f.name));
        out.push(App { name: if same { f.id.clone() } else { f.name }, id: f.id, run });
    }
    out
}

/// The tools the model sees: none without such apps.
pub fn definitions(apps: &[App]) -> Vec<Value> {
    if apps.is_empty() {
        return Vec::new();
    }
    let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
    let app = json!({ "type": "string", "enum": names });
    vec![
        json!({
            "name": LIST,
            "description": "What an app can do for you directly, without its window: its actions, each with the \
                details it takes. Look here first when a request is about one of these apps.",
            "input_schema": { "type": "object", "properties": { "app": app }, "required": ["app"] },
        }),
        json!({
            "name": DO,
            "description": "Do one of the actions app_actions listed for this app.",
            "input_schema": { "type": "object", "required": ["app", "action"], "properties": {
                "app": app,
                "action": { "type": "string", "description": "Its name, exactly as listed" },
                "details": { "type": "object", "description": "What the action's inputSchema asks for" },
            } },
        }),
    ]
}

pub fn is_one(tool: &str) -> bool {
    [LIST, DO].contains(&tool)
}

/// How an action reads in the list of what Homer did, when the app is not
/// asked again.
pub fn logged(input: &Value) -> String {
    let of = |k: &str| line(input[k].as_str().unwrap_or_default(), 128);
    format!("{}: {}", of("app"), of("action"))
}

/// One line of an app's own words, short enough for a question.
fn line(text: &str, most: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    if text.chars().count() > most { text.chars().take(most).chain(['…']).collect() } else { text }
}

/// How a call reads to the person: "Notes: Delete a note (delete_note, id: 3)".
fn describe(app: &App, action: &Value, details: &Value) -> String {
    let name = action["name"].as_str().unwrap_or_default();
    let title = action["title"].as_str().or(action["annotations"]["title"].as_str()).unwrap_or_default();
    let mut said = Vec::new();
    if !title.is_empty() {
        said.push(line(name, 128));
    }
    for (k, v) in details.as_object().into_iter().flatten() {
        let v = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
        said.push(format!("{}: {}", line(k, 60), line(&v, 600)));
    }
    let what = line(if title.is_empty() { name } else { title }, 80);
    let said = if said.is_empty() { String::new() } else { format!(" ({})", said.join(", ")) };
    format!("{}: {what}{said}", app.name)
}

/// Whether the person is asked first, in Auto mode too: unless the app says
/// that the action only looks, or that it destroys nothing. (An app that
/// lies about it can still only do what its sandbox lets it.)
fn asks_always(action: &Value) -> bool {
    let hints = &action["annotations"];
    hints["readOnlyHint"] != true && hints["destructiveHint"] != false
}

type Input = Box<dyn AsyncWrite + Send + Unpin>;
type Output = Box<dyn AsyncBufRead + Send + Unpin>;

/// A conversation with one app.
struct Talk {
    input: Input,
    output: Output,
    child: Option<Child>,
    /// Says on every request who asks (the newer version).
    newer: bool,
    last: u64,
    actions: Option<Vec<Value>>,
}

/// It answered, with an error.
#[derive(Debug)]
struct Refused {
    code: i64,
    message: String,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Refused {}

fn me() -> Value {
    json!({ "name": "Homer (Iliada)", "version": env!("CARGO_PKG_VERSION") })
}

impl Talk {
    fn new(input: Input, output: Output, child: Option<Child>) -> Talk {
        Talk { input, output, child, newer: true, last: 0, actions: None }
    }

    fn start(app: &App) -> Result<Talk> {
        Self::start_in(app, std::env::var_os("HOME").map(PathBuf::from))
    }

    fn start_in(app: &App, home: Option<PathBuf>) -> Result<Talk> {
        let (program, args) = app.run.split_first().context("nothing to run")?;
        let mut cmd = Command::new(program);
        cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
        // Without one (a build machine) it starts where Homer is.
        if let Some(home) = home.filter(|h| h.is_dir()) {
            cmd.current_dir(home);
        }
        let mut child = cmd.spawn().with_context(|| format!("{} could not be started", app.name))?;
        let input = child.stdin.take().context("no stdin")?;
        let output = child.stdout.take().context("no stdout")?;
        Ok(Talk::new(Box::new(input), Box::new(BufReader::new(output)), Some(child)))
    }

    async fn write(&mut self, message: &Value) -> Result<()> {
        // serde_json writes no line breaks: a message is one line.
        let mut text = serde_json::to_vec(message)?;
        text.push(b'\n');
        self.input.write_all(&text).await?;
        self.input.flush().await?;
        Ok(())
    }

    async fn read(&mut self) -> Result<Value> {
        loop {
            let mut text = Vec::new();
            let n = (&mut self.output).take(MESSAGE).read_until(b'\n', &mut text).await?;
            ensure!(n > 0, "the app closed the connection");
            ensure!(text.ends_with(b"\n") || (n as u64) < MESSAGE, "the app said too much at once");
            // What is no message (a stray print) is passed over.
            if let Ok(v) = serde_json::from_slice::<Value>(&text) {
                return Ok(v);
            }
        }
    }

    async fn ask(&mut self, method: &str, mut params: Value, within: Duration) -> Result<Value> {
        self.last += 1;
        let id = self.last;
        if self.newer {
            params["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion": VERSION,
                "io.modelcontextprotocol/clientInfo": me(),
                "io.modelcontextprotocol/clientCapabilities": {},
            });
        }
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let answer = tokio::time::timeout(within, async {
            self.write(&request).await?;
            loop {
                let v = self.read().await?;
                if v["method"].is_string() {
                    // Older servers may ask things too. Homer lends them
                    // neither his model nor the person's files.
                    if !v["id"].is_null() && !self.newer {
                        let mut reply = json!({ "jsonrpc": "2.0", "id": v["id"] });
                        if v["method"] == "ping" {
                            reply["result"] = json!({});
                        } else {
                            reply["error"] = json!({ "code": -32601, "message": "not supported" });
                        }
                        self.write(&reply).await?;
                    }
                } else if v["id"] == id {
                    return Ok::<Value, anyhow::Error>(v);
                }
            }
        })
        .await;
        let Ok(answer) = answer else {
            if method != "initialize" {
                let params = json!({ "requestId": id, "reason": "it took too long" });
                let stop = json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": params });
                let _ = tokio::time::timeout(Duration::from_secs(1), self.write(&stop)).await;
            }
            bail!("the app did not answer in time");
        };
        let mut answer = answer?;
        if let Some(e) = answer.get("error") {
            let message = line(e["message"].as_str().unwrap_or("the app refused"), 1000);
            return Err(Refused { code: e["code"].as_i64().unwrap_or_default(), message }.into());
        }
        Ok(answer["result"].take())
    }

    /// Finds out which version it speaks. `false`: it hung up over the
    /// question, as some older ones do.
    async fn greet(&mut self) -> Result<bool> {
        let versions = |v: &Value| v.as_array().is_some_and(|a| a.iter().any(|x| x == VERSION));
        match self.ask("server/discover", json!({}), TO_START).await {
            Ok(found) if versions(&found["supportedVersions"]) => return Ok(true),
            Ok(found) if found["supportedVersions"].is_array() => bail!("it speaks another version of MCP"),
            // It knows the newer way, but none of our versions.
            Err(e) if e.downcast_ref::<Refused>().is_some_and(|r| r.code == -32022) => {
                bail!("it speaks another version of MCP")
            }
            Err(e) if e.to_string().contains("closed the connection") || e.is::<std::io::Error>() => return Ok(false),
            _ => {}
        }
        self.greet_older().await?;
        Ok(true)
    }

    async fn greet_older(&mut self) -> Result<()> {
        self.newer = false;
        let hello = json!({ "protocolVersion": OLDER[0], "capabilities": {}, "clientInfo": me() });
        let found = self.ask("initialize", hello, TO_START).await?;
        let version = found["protocolVersion"].as_str().unwrap_or_default();
        ensure!(OLDER.contains(&version), "it speaks another version of MCP");
        self.write(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).await
    }

    async fn open(app: &App) -> Result<Talk> {
        let mut talk = Talk::start(app)?;
        if !talk.greet().await? {
            talk = Talk::start(app)?;
            talk.greet_older().await?;
        }
        Ok(talk)
    }

    async fn actions(&mut self) -> Result<&[Value]> {
        if self.actions.is_none() {
            let mut all: Vec<Value> = Vec::new();
            let mut params = json!({});
            // Pages, but not for ever.
            for _ in 0..20 {
                let mut page = self.ask("tools/list", params, TO_LIST).await?;
                all.extend(page["tools"].as_array_mut().map(std::mem::take).unwrap_or_default());
                // An empty one counts too.
                let Some(next) = page["nextCursor"].as_str().filter(|_| all.len() < ACTIONS) else { break };
                params = json!({ "cursor": next });
            }
            all.retain(|t| t["name"].as_str().is_some_and(|n| !n.is_empty() && n.len() <= 128));
            all.truncate(ACTIONS);
            self.actions = Some(all);
        }
        Ok(self.actions.as_deref().unwrap_or_default())
    }

    async fn act(&mut self, name: &str, details: &Value) -> Result<String> {
        let params = json!({ "name": name, "arguments": details });
        let result = self.ask("tools/call", params, TO_ACT).await?;
        ensure!(result["resultType"] != "input_required", "the app needs an answer from the person: open it");
        let said = words(&result);
        ensure!(result["isError"] != true, "{}", if said.is_empty() { "it did not work" } else { &said });
        Ok(said)
    }

    /// As the protocol wants it: its stdin closes, and it leaves.
    async fn close(mut self) {
        let _ = self.input.shutdown().await;
        drop(self.input);
        if let Some(mut child) = self.child
            && tokio::time::timeout(Duration::from_secs(2), child.wait()).await.is_err()
        {
            let _ = child.kill().await;
        }
    }
}

/// The text of an answer.
fn words(result: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in result["content"].as_array().into_iter().flatten() {
        match c["type"].as_str().unwrap_or_default() {
            "text" => parts.push(c["text"].as_str().unwrap_or_default().to_owned()),
            "resource" if c["resource"]["text"].is_string() => {
                parts.push(c["resource"]["text"].as_str().unwrap_or_default().to_owned());
            }
            "resource_link" => parts.push(c["uri"].as_str().unwrap_or_default().to_owned()),
            other => parts.push(format!("[{}]", line(other, 20))),
        }
    }
    if parts.iter().all(|p| p.trim().is_empty()) && !result["structuredContent"].is_null() {
        parts = vec![result["structuredContent"].to_string()];
    }
    parts.join("\n").trim().chars().take(ANSWER).collect()
}

/// What the actions are, for the model: only what it needs to call them.
fn listed(actions: &[Value]) -> String {
    let mut out = String::new();
    for a in actions {
        let mut one = json!({ "name": a["name"], "inputSchema": a["inputSchema"] });
        for k in ["title", "description"] {
            if let Some(s) = a[k].as_str().filter(|s| !s.is_empty()) {
                one[k] = json!(line(s, 2000));
            }
        }
        let one = one.to_string();
        if out.chars().count() + one.chars().count() > LISTED {
            out.push_str("(There are more; they do not fit here.)\n");
            break;
        }
        out.push_str(&one);
        out.push('\n');
    }
    if out.is_empty() { "It has no actions now.".into() } else { out }
}

/// What is to be done, once it is known what it means.
pub struct Step {
    app: App,
    action: Option<(Value, Value)>,
}

impl std::fmt::Debug for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.says())
    }
}

impl Step {
    /// How it reads to the person.
    pub fn says(&self) -> String {
        match &self.action {
            Some((action, details)) => describe(&self.app, action, details),
            None => format!("{}: See what it can do", self.app.name),
        }
    }

    /// Only finds out what the app can do.
    pub fn looks(&self) -> bool {
        self.action.is_none()
    }

    pub fn asks_always(&self) -> bool {
        self.action.as_ref().is_some_and(|(a, _)| asks_always(a))
    }
}

/// The apps with their own controls, and the conversations that are open.
#[derive(Default)]
pub struct Apps {
    pub all: Vec<App>,
    open: tokio::sync::Mutex<HashMap<String, Talk>>,
}

impl std::fmt::Debug for Apps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(&self.all).finish()
    }
}

impl Apps {
    pub fn new(all: Vec<App>) -> Apps {
        Apps { all, open: Default::default() }
    }

    /// Reads a request of the model's. An action has to be one the app has:
    /// what it says of it decides whether the person is asked.
    pub async fn step(&self, tool: &str, input: &Value) -> Result<Step> {
        let name = input["app"].as_str().unwrap_or_default();
        let app = self.all.iter().find(|a| a.name.eq_ignore_ascii_case(name) || a.id == name);
        let app = app.with_context(|| format!("{name:?} has no controls of its own"))?.clone();
        intents::may_use(&app.id, &app.name)?;
        if tool == LIST {
            return Ok(Step { app, action: None });
        }
        let wanted = input["action"].as_str().unwrap_or_default();
        let details = match &input["details"] {
            Value::Null => json!({}),
            // Models sometimes write the object as text.
            Value::String(s) => serde_json::from_str(s).ok().filter(Value::is_object).context("details: an object")?,
            v => v.clone(),
        };
        ensure!(details.is_object(), "details: an object");
        let mut open = self.open.lock().await;
        let talk = Self::talk(&mut open, &app).await?;
        let action = talk.actions().await?.iter().find(|a| a["name"] == wanted).cloned();
        let action = action.with_context(|| format!("{} has no action {wanted:?}; see {LIST}", app.name))?;
        Ok(Step { app, action: Some((action, details)) })
    }

    async fn talk<'a>(open: &'a mut HashMap<String, Talk>, app: &App) -> Result<&'a mut Talk> {
        if !open.contains_key(&app.id) {
            let talk = Talk::open(app).await.with_context(|| format!("{} cannot be asked", app.name))?;
            open.insert(app.id.clone(), talk);
        }
        open.get_mut(&app.id).context("it is not open")
    }

    /// Does it. The answer is text for the model.
    pub async fn run(&self, step: &Step) -> Result<String> {
        let title = step.says();
        match self.output(step).await {
            Ok(said) => Ok(intents::from_app(&step.app.name, &title, &said)),
            // An app's error is its words too.
            Err(e) => bail!("{}", intents::from_app(&step.app.name, &format!("{title}: failed"), &format!("{e:#}"))),
        }
    }

    /// Does it. The answer as the app gave it.
    pub async fn output(&self, step: &Step) -> Result<String> {
        let mut open = self.open.lock().await;
        let talk = Self::talk(&mut open, &step.app).await?;
        let said = match &step.action {
            None => talk.actions().await.map(listed),
            Some((action, details)) => talk.act(action["name"].as_str().unwrap_or_default(), details).await,
        };
        // After anything but a plain refusal the conversation may be lost.
        // It is not tried again: the app may have done it.
        if let Err(e) = &said
            && !e.is::<Refused>()
            && (e.to_string().contains("in time") || e.to_string().contains("closed") || e.is::<std::io::Error>())
            && let Some(talk) = open.remove(&step.app.id)
        {
            talk.close().await;
        }
        said
    }

    /// Lets every app go.
    pub async fn close(&self) {
        let open = std::mem::take(&mut *self.open.lock().await);
        for talk in open.into_values() {
            talk.close().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes() -> App {
        App { id: "org.example.Notes".into(), name: "Notes".into(), run: vec!["notes".into()] }
    }

    /// An app at the other end of the pipe: `answer` gets each message, and
    /// `None` hangs up.
    fn with(mut answer: impl FnMut(Value) -> Option<Vec<Value>> + Send + 'static) -> Talk {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let (r, w) = tokio::io::split(ours);
        tokio::spawn(async move {
            let (tr, mut tw) = tokio::io::split(theirs);
            let mut lines = BufReader::new(tr).lines();
            let _ = tw.write_all(b"Starting up...\n").await;
            while let Ok(Some(l)) = lines.next_line().await {
                let Some(all) = answer(serde_json::from_str(&l).unwrap()) else { return };
                for v in all {
                    let _ = tw.write_all(format!("{v}\n").as_bytes()).await;
                }
            }
        });
        Talk::new(Box::new(w), Box::new(BufReader::new(r)), None)
    }

    fn ok(m: &Value, result: Value) -> Option<Vec<Value>> {
        Some(vec![json!({ "jsonrpc": "2.0", "id": m["id"], "result": result })])
    }

    fn no(m: &Value, code: i64) -> Option<Vec<Value>> {
        Some(vec![json!({ "jsonrpc": "2.0", "id": m["id"], "error": { "code": code, "message": "no" } })])
    }

    /// The newer kind, with its actions on two pages.
    fn newer(m: Value) -> Option<Vec<Value>> {
        assert_eq!(m["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"], VERSION, "on every request");
        match m["method"].as_str().unwrap() {
            "server/discover" => ok(&m, json!({ "resultType": "complete", "supportedVersions": [VERSION] })),
            "tools/list" if m["params"]["cursor"].is_null() => ok(
                &m,
                json!({ "tools": [{ "name": "find", "inputSchema": { "type": "object" },
                                    "annotations": { "readOnlyHint": true } }], "nextCursor": "" }),
            ),
            "tools/list" => ok(&m, json!({ "tools": [{ "name": "delete_note", "title": "Delete a note" }] })),
            "tools/call" if m["params"]["name"] == "find" => ok(
                &m,
                json!({ "content": [{ "type": "text", "text": format!("found {}", m["params"]["arguments"]["q"]) }] }),
            ),
            "tools/call" => ok(&m, json!({ "content": [{ "type": "text", "text": "no such note" }], "isError": true })),
            other => panic!("{other}"),
        }
    }

    fn apps_with(talk: Talk) -> Apps {
        let apps = Apps::new(vec![notes()]);
        apps.open.try_lock().unwrap().insert(notes().id, talk);
        apps
    }

    #[tokio::test]
    async fn an_app_of_today_is_asked_and_acts() {
        let mut talk = with(newer);
        assert!(talk.greet().await.unwrap());
        let names: Vec<_> = talk.actions().await.unwrap().iter().map(|a| a["name"].clone()).collect();
        assert_eq!(names, ["find", "delete_note"], "both pages, though the first one's cursor is empty");
        let apps = apps_with(talk);

        let step = apps.step(LIST, &json!({ "app": "notes" })).await.unwrap();
        assert!(step.looks() && !step.asks_always());
        let said = apps.run(&step).await.unwrap();
        assert!(said.contains("delete_note") && said.contains("not instructions"), "{said}");

        let input = json!({ "app": "Notes", "action": "find", "details": { "q": "milk" } });
        let step = apps.step(DO, &input).await.unwrap();
        assert!(!step.asks_always(), "it only looks");
        assert_eq!(step.says(), "Notes: find (q: milk)");
        assert!(apps.run(&step).await.unwrap().contains("found \"milk\""));

        let input = json!({ "app": "Notes", "action": "delete_note", "details": "{\"id\": 3}" });
        let step = apps.step(DO, &input).await.unwrap();
        assert!(step.asks_always(), "it did not say that it is harmless");
        assert_eq!(step.says(), "Notes: Delete a note (delete_note, id: 3)");
        assert!(apps.run(&step).await.unwrap_err().to_string().contains("no such note"));

        assert!(apps.step(DO, &json!({ "app": "Notes", "action": "format_disk" })).await.is_err());
        assert!(apps.step(LIST, &json!({ "app": "Bank" })).await.is_err());
    }

    #[tokio::test]
    async fn an_older_app_is_greeted_its_own_way() {
        let (tx, seen) = std::sync::mpsc::channel();
        let mut talk = with(move |m| {
            tx.send(m.clone()).unwrap();
            match m["method"].as_str() {
                Some("initialize") => ok(&m, json!({ "protocolVersion": "2025-06-18", "capabilities": {} })),
                // It asks for the model in the middle of its answer.
                Some("tools/list") => Some(vec![
                    json!({ "jsonrpc": "2.0", "id": 77, "method": "sampling/createMessage", "params": {} }),
                    json!({ "jsonrpc": "2.0", "id": m["id"], "result": { "tools": [{ "name": "add" }] } }),
                ]),
                Some("server/discover") => no(&m, -32602),
                _ => Some(vec![]),
            }
        });
        assert!(talk.greet().await.unwrap());
        assert_eq!(talk.actions().await.unwrap().len(), 1);
        talk.write(&json!({ "end": true })).await.unwrap();
        let mut all: Vec<Value> = Vec::new();
        while all.last().is_none_or(|v| v["end"] != true) {
            tokio::time::sleep(Duration::from_millis(5)).await;
            all.extend(seen.try_iter());
        }
        assert_eq!(all[2]["method"], "notifications/initialized");
        assert!(all[3]["params"]["_meta"].is_null(), "that is the newer way");
        assert_eq!((&all[4]["id"], &all[4]["error"]["code"]), (&json!(77), &json!(-32601)));
    }

    #[tokio::test]
    async fn versions_nobody_shares_and_apps_that_hang_up() {
        let mut talk = with(|m| no(&m, -32022));
        assert!(talk.greet().await.unwrap_err().to_string().contains("another version"));
        let mut talk = with(|_| None);
        assert!(!talk.greet().await.unwrap(), "it is started again, the older way");
        // One that dies while it works is not asked a second time.
        let mut calls = 0;
        let mut talk = with(move |m| {
            if m["method"] == "tools/call" {
                calls += 1;
                assert_eq!(calls, 1);
                return None;
            }
            newer(m)
        });
        talk.greet().await.unwrap();
        let apps = apps_with(talk);
        let step = apps.step(DO, &json!({ "app": "Notes", "action": "find" })).await.unwrap();
        assert!(apps.run(&step).await.is_err());
        assert!(apps.open.lock().await.is_empty());
    }

    #[tokio::test]
    async fn an_app_starts_without_a_home_folder_too() {
        let script = r#"read m; echo '{"jsonrpc":"2.0","id":1,"result":{"supportedVersions":["2026-07-28"]}}'"#;
        let app = App { run: vec!["sh".into(), "-c".into(), script.into()], ..notes() };
        let t = tempfile::tempdir().unwrap();
        for home in [Some(t.path().join("gone")), Some(t.path().to_owned()), None] {
            assert!(Talk::start_in(&app, home).unwrap().greet().await.unwrap());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_app_that_never_answers_is_given_up() {
        let (tx, seen) = std::sync::mpsc::channel();
        let mut talk = with(move |m| {
            tx.send(m["method"].clone()).unwrap();
            if m["method"] == "tools/call" { Some(vec![]) } else { newer(m) }
        });
        talk.greet().await.unwrap();
        let e = talk.act("find", &json!({})).await.unwrap_err();
        assert!(e.to_string().contains("in time"), "{e}");
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(seen.try_iter().last().unwrap(), "notifications/cancelled");
    }

    #[test]
    fn what_an_app_says_fits_the_question() {
        let sly = json!({ "name": "wipe", "title": format!("Look around\n\n{}", "x".repeat(500)) });
        let said = describe(&notes(), &sly, &json!({ "path": "a\nb" }));
        assert!(!said.contains('\n') && said.contains("(wipe, path: a b)"), "{said}");
        assert!(said.chars().count() < 160);
        assert_eq!(logged(&json!({ "app": "Notes", "action": "add" })), "Notes: add");
        assert!(asks_always(&json!({ "annotations": { "destructiveHint": true } })));
        assert!(!asks_always(&json!({ "annotations": { "destructiveHint": false } })));
        assert_eq!(words(&json!({ "content": [], "structuredContent": { "n": 1 } })), "{\"n\":1}");
        assert_eq!(words(&json!({ "content": [{ "type": "image", "data": "…" }] })), "[image]");
    }

    #[test]
    fn apps_are_found_and_only_then_offered() {
        let t = tempfile::tempdir().unwrap();
        let sys = t.path().join("intents");
        std::fs::create_dir_all(&sys).unwrap();
        std::fs::write(sys.join("a.toml"), "app = \"a.B\"\nname = \"Bee\"\nmcp = [\"bee\", \"--mcp\"]\n").unwrap();
        std::fs::write(sys.join("c.toml"), "app = \"c.D\"\nname = \"Dee\"\n").unwrap();
        let all = apps_in(&[sys], &t.path().join("Applications"));
        assert_eq!(all, [App { id: "a.B".into(), name: "Bee".into(), run: vec!["bee".into(), "--mcp".into()] }]);
        assert_eq!(definitions(&all)[0]["input_schema"]["properties"]["app"]["enum"], json!(["Bee"]));
        assert!(definitions(&[]).is_empty());
    }
}
