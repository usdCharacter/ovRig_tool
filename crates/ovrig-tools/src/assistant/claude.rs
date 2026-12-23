//! Claude, through the Claude Code the user already has.
//!
//! Claude Code runs headless (`claude -p`) and does its own signing in, so
//! ovRig never sees an account's token: whatever plan Claude Code is signed
//! in to is the one used. It gets none of its own tools, so it can touch
//! neither files nor a shell, none of the user's settings or hooks, and no
//! MCP server but the app's ([`super::server`]).
//!
//! <https://code.claude.com/docs/en/headless>

use super::json::Json;
use super::server::{secret, Call, Server, NAME};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Names another `claude` to run.
pub const PROGRAM_VAR: &str = "OVRIG_CLAUDE";
/// Names a gateway to ask through from the start, as `/server` does.
pub const SERVER_VAR: &str = "OVRIG_ASSISTANT_SERVER";
/// Names the model to ask for from the start, as `/model` does.
pub const MODEL_VAR: &str = "OVRIG_ASSISTANT_MODEL";
/// Names the effort to ask for from the start, as `/effort` does.
pub const EFFORT_VAR: &str = "OVRIG_ASSISTANT_EFFORT";
/// The efforts Claude Code takes, least first.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
/// Rounds of tool use in one reply.
const MOST_TURNS: &str = "40";

/// What to ask.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Question {
    /// The chat so far and the new message, as one prompt.
    pub prompt: String,
    /// What the assistant is told about itself and the app.
    pub system: String,
    /// The model, by Claude Code's name for it; its own default when none.
    pub model: Option<String>,
    /// How hard to think, one of [`EFFORTS`]; the model's own when none.
    pub effort: Option<String>,
    /// The tools, as MCP describes them.
    pub tools: Json,
    /// A gateway to ask through, such as Switchyard, in place of the one
    /// Claude Code's own ANTHROPIC_BASE_URL names.
    pub server: Option<String>,
}

/// Something that happened to a reply.
#[derive(Debug)]
pub enum Event {
    /// The model that answers, by its full name.
    Model(String),
    /// More of the answer.
    Text(String),
    /// A tool to run; its answer goes back through the call.
    Call(Call),
    /// The reply is over, or why it failed.
    Done(Result<(), String>),
}

/// A reply on its way. Dropping it stops it.
pub struct Reply {
    /// What has happened, in order.
    pub events: Receiver<Event>,
    running: Arc<Running>,
}

#[derive(Default)]
struct Running {
    stop: AtomicBool,
    child: Mutex<Option<Child>>,
}

impl Running {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn kill(&self) {
        if let Ok(mut child) = self.child.lock() {
            if let Some(child) = child.as_mut() {
                let _ = child.kill();
            }
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        self.running.stop.store(true, Ordering::Relaxed);
        self.running.kill();
    }
}

impl Reply {
    /// A reply whose events the caller sends, for tests.
    #[cfg(test)]
    pub fn scripted() -> (Sender<Event>, Reply) {
        let (send, events) = channel();
        let running = Arc::default();
        (send, Reply { events, running })
    }
}

/// Asks, on a thread of its own.
pub fn ask(question: Question) -> Reply {
    let (send, events) = channel();
    let running: Arc<Running> = Arc::default();
    let shared = running.clone();
    let failed = send.clone();
    let started = std::thread::Builder::new()
        .name("ovrig-assistant".into())
        .spawn(move || {
            let result = run(&question, &shared, &send);
            let _ = send.send(Event::Done(result));
        });
    if let Err(error) = started {
        let _ = failed.send(Event::Done(Err(error.to_string())));
    }
    Reply { events, running }
}

/// The host an address names.
fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let rest = rest.split('/').next().unwrap_or_default();
    if rest.starts_with('[') {
        return rest.split_inclusive(']').next().unwrap_or_default();
    }
    rest.split(':').next().unwrap_or_default()
}

/// Whether a gateway may be asked at `text`.
pub fn is_address(text: &str) -> bool {
    let schemed = text.starts_with("http://") || text.starts_with("https://");
    schemed && !host(text).is_empty() && !text.contains('@')
}

/// Whether what is sent to an address can be read on the way there: plain
/// http to another machine.
pub fn is_open(address: &str) -> bool {
    let here = ["localhost", "127.0.0.1", "[::1]"].contains(&host(address));
    !address.starts_with("https://") && !here
}

/// The gateway a question goes to, if any: the one the console has, else the
/// one Claude Code's environment names.
pub fn gateway(server: Option<&str>) -> Option<String> {
    gateway_in(server, |name| std::env::var(name).ok())
}

fn gateway_in(server: Option<&str>, set: impl Fn(&str) -> Option<String>) -> Option<String> {
    server
        .map(str::to_string)
        .or_else(|| set("ANTHROPIC_BASE_URL").filter(|v| !v.is_empty()))
        .filter(|address| !is_anthropic(address))
}

/// Whether an address is Anthropic's own and not a gateway's.
fn is_anthropic(address: &str) -> bool {
    let host = host(address);
    host == "anthropic.com" || host.ends_with(".anthropic.com")
}

/// Sets how Claude Code reaches a model. Through a gateway the keys in the
/// environment are the gateway's and stay. Without one they go: Claude Code
/// would bill them and not the sign in.
fn route(command: &mut Command, question: &Question, set: impl Fn(&str) -> Option<String>) {
    let given = |name: &str| set(name).filter(|v| !v.is_empty());
    let Some(gateway) = gateway_in(question.server.as_deref(), &set) else {
        command
            .env_remove("ANTHROPIC_API_KEY")
            .env_remove("ANTHROPIC_AUTH_TOKEN");
        return;
    };
    let keyed = ["ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY"]
        .iter()
        .any(|name| given(name).is_some());
    if is_open(&gateway) && !keyed {
        // Claude Code shows a gateway without a key its own sign in, which
        // has no business on an open wire. A token of no worth goes there
        // in its place, and what else could sign in is taken out.
        command.env("ANTHROPIC_AUTH_TOKEN", "ovrig");
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("CLAUDE_CODE_") {
                command.env_remove(name);
            }
        }
    }
    command
        .env("ANTHROPIC_BASE_URL", gateway)
        // No calls on the side, such as for a title nobody sees.
        .env("CLAUDE_CODE_DISABLE_TERMINAL_TITLE", "1")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    let model = question.model.clone().or_else(|| given("ANTHROPIC_MODEL"));
    if let Some(model) = model {
        // A gateway knows its own routes alone, so what Claude Code asks
        // of a smaller model on the side goes to this one too.
        for tier in ["OPUS", "SONNET", "HAIKU"] {
            let name = format!("ANTHROPIC_DEFAULT_{tier}_MODEL");
            if given(&name).is_none() {
                command.env(name, &model);
            }
        }
    }
}

/// Where Claude Code's installers put it, for a PATH that leaves it out.
fn install_places(home: &Path) -> Vec<PathBuf> {
    if cfg!(windows) {
        let local = home.join("AppData/Local");
        vec![
            home.join(".local/bin/claude.exe"),
            local.join("Programs/claude/claude.exe"),
            local.join("Microsoft/WinGet/Links/claude.exe"),
            home.join("AppData/Roaming/npm/claude.cmd"),
        ]
    } else {
        let mut places = vec![
            home.join(".local/bin/claude"),
            home.join(".claude/local/claude"),
            home.join(".npm-global/bin/claude"),
        ];
        places.extend(["/opt/homebrew/bin/claude", "/usr/local/bin/claude"].map(PathBuf::from));
        places
    }
}

fn find() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os(PROGRAM_VAR).filter(|v| !v.is_empty()) {
        return Some(named.into());
    }
    let names: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let installed = home.map(|h| install_places(Path::new(&h)));
    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .chain(installed.unwrap_or_default())
        .find(|p| p.is_file())
}

/// A folder only this user can read, gone when this is dropped. Claude Code
/// runs in it, so no project's CLAUDE.md is picked up, and the key to the
/// tools is written there.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> std::io::Result<Scratch> {
        let path = std::env::temp_dir().join(format!("ovrig_assistant_{}", &secret()[..16]));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path)?;
        Ok(Scratch(path))
    }

    fn write(&self, name: &str, text: &str) -> std::io::Result<PathBuf> {
        let path = self.0.join(name);
        std::fs::write(&path, text)?;
        Ok(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(question: &Question, running: &Running, send: &Sender<Event>) -> Result<(), String> {
    let program = find().ok_or(
        "Claude Code is not installed. Get it from https://code.claude.com/docs/en/setup, then run: claude auth login",
    )?;
    let said = |what: &str, error: std::io::Error| format!("{what}: {error}");
    let calls = send.clone();
    let server = Server::start(question.tools.clone(), move |call| {
        calls.send(Event::Call(call)).is_ok()
    })
    .map_err(|e| said("The assistant's tools could not be served", e))?;
    let scratch = Scratch::new().map_err(|e| said("No temporary folder", e))?;
    let write = |name: &str, text: &str| {
        scratch
            .write(name, text)
            .map_err(|e| said("The temporary folder cannot be written", e))
    };
    let system = write("system.txt", &question.system)?;
    let config = write("mcp.json", &server.config().to_string())?;
    let errors = write("errors.txt", "")?;
    let error_file = std::fs::File::create(&errors).map_err(|e| said("No error log", e))?;

    let mut command = Command::new(&program);
    command
        .args(["-p", "--output-format", "stream-json", "--verbose"])
        .arg("--include-partial-messages")
        .arg("--system-prompt-file")
        .arg(&system)
        .args(["--tools", "", "--setting-sources", ""])
        .args(["--no-session-persistence", "--disable-slash-commands"])
        .args(["--max-turns", MOST_TURNS, "--strict-mcp-config"])
        .arg("--mcp-config")
        .arg(&config)
        .args(["--allowedTools", &format!("mcp__{NAME}")]);
    if let Some(model) = &question.model {
        command.args(["--model", model]);
    }
    if let Some(effort) = &question.effort {
        command.args(["--effort", effort]);
    }
    route(&mut command, question, |name| std::env::var(name).ok());
    command
        .current_dir(&scratch.0)
        .env_remove("CLAUDECODE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(error_file);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|e| said("Claude Code did not start", e))?;
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    if let Ok(mut slot) = running.child.lock() {
        *slot = Some(child);
    }
    if running.stopped() {
        running.kill();
    }
    if let Some(mut stdin) = stdin {
        // A child that is gone already says why below.
        let _ = stdin.write_all(question.prompt.as_bytes());
    }
    let mut lines = Lines::default();
    for line in BufReader::new(stdout.ok_or("Claude Code has no output")?).lines() {
        let Ok(line) = line else { break };
        let text = lines.read(&line);
        if let Some(model) = lines.model.take() {
            let _ = send.send(Event::Model(model));
        }
        if let Some(text) = text {
            let _ = send.send(Event::Text(text));
        }
        if lines.over.is_some() {
            break;
        }
    }
    let child = running.child.lock().ok().and_then(|mut slot| slot.take());
    if let Some(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
    lines.over.unwrap_or_else(|| {
        let errors = std::fs::read(&errors).unwrap_or_default();
        let errors = String::from_utf8_lossy(&errors);
        let last = errors.lines().rev().find(|l| !l.trim().is_empty());
        Err(last
            .unwrap_or("Claude Code stopped without answering.")
            .to_string())
    })
}

/// Reads Claude Code's `stream-json` lines.
#[derive(Default)]
struct Lines {
    /// Whether any of the answer has come.
    spoke: bool,
    /// The next text follows a tool, so it starts a paragraph.
    gap: bool,
    /// The model that answers, once it is known.
    model: Option<String>,
    /// How it ended, once it has.
    over: Option<Result<(), String>>,
}

impl Lines {
    /// The text a line adds to the answer.
    fn read(&mut self, line: &str) -> Option<String> {
        let data = Json::parse(line).ok()?;
        match data.get("type").str()? {
            "system" if data.get("subtype").str() == Some("init") => {
                self.model = data.get("model").str().map(str::to_string);
                None
            }
            "stream_event" => {
                let event = data.get("event");
                match event.get("type").str()? {
                    "message_start" => {
                        self.gap = self.spoke;
                        None
                    }
                    "content_block_delta" => {
                        let text = event.get("delta").get("text").str()?;
                        self.spoke = true;
                        let gap = std::mem::take(&mut self.gap);
                        Some(format!("{}{text}", if gap { "\n\n" } else { "" }))
                    }
                    _ => None,
                }
            }
            "result" => {
                let said = data.get("result").str().unwrap_or_default();
                if data.get("is_error").bool() == Some(true) {
                    self.over = Some(Err(failure(said, data.get("subtype").str())));
                    return None;
                }
                self.over = Some(Ok(()));
                (!self.spoke && !said.is_empty()).then(|| said.to_string())
            }
            _ => None,
        }
    }
}

/// Why a reply failed, in words that say what to do about it.
fn failure(said: &str, kind: Option<&str>) -> String {
    let low = said.to_lowercase();
    if low.contains("/login") || low.contains("not logged in") {
        return "Claude Code is not signed in. Run in a terminal: claude auth login".into();
    }
    match kind {
        Some("error_max_turns") => {
            format!("Stopped after {MOST_TURNS} steps. Ask it to go on if it was not done.")
        }
        _ if said.is_empty() => "Claude Code stopped with an error.".into(),
        _ => said.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gateway_keeps_its_key_and_anthropic_does_not_bill_one() {
        let keys = |question: &Question, base: &str| {
            let mut command = Command::new("claude");
            route(&mut command, question, |name| {
                (name == "ANTHROPIC_BASE_URL").then(|| base.to_string())
            });
            let text = |v: &std::ffi::OsStr| v.to_string_lossy().into_owned();
            command
                .get_envs()
                .map(|(k, v)| (text(k), v.map(text)))
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        let plain = Question::default();
        for base in ["", "https://api.anthropic.com"] {
            let set = keys(&plain, base);
            assert_eq!(set.get("ANTHROPIC_API_KEY"), Some(&None), "{base}");
            assert_eq!(set.get("ANTHROPIC_AUTH_TOKEN"), Some(&None));
        }
        let local = "http://127.0.0.1:4000";
        let set = keys(&plain, local);
        assert!(!set.contains_key("ANTHROPIC_API_KEY"), "the gateway's own");
        let asked = Question {
            model: Some("switchyard".into()),
            server: Some(local.into()),
            ..Question::default()
        };
        let set = keys(&asked, "https://api.anthropic.com");
        assert_eq!(set["ANTHROPIC_BASE_URL"].as_deref(), Some(local));
        let haiku = &set["ANTHROPIC_DEFAULT_HAIKU_MODEL"];
        assert_eq!(haiku.as_deref(), Some("switchyard"));
        assert!(!is_anthropic("http://anthropic.com.example:1/"));
        for bad in ["http://localhost@gate.example", "https://", "gate"] {
            assert!(!is_address(bad), "{bad}");
        }
        // The sign in goes to a gateway here or over https, and to no other.
        for (address, open) in [
            ("http://[::1]:4000", false),
            ("http://localhost:4000", false),
            ("https://gate.example/v", false),
            ("http://192.168.0.5:4000", true),
            ("http://localhost.example", true),
        ] {
            assert!(is_address(address), "{address}");
            let token = keys(&plain, address).get("ANTHROPIC_AUTH_TOKEN").cloned();
            let want = open.then(|| Some("ovrig".to_string()));
            assert_eq!(token, want, "{address}");
        }
    }

    fn delta(text: &str) -> String {
        format!(
            r#"{{"type":"stream_event","event":{{"type":"content_block_delta","delta":{{"type":"text_delta","text":"{text}"}}}}}}"#
        )
    }

    #[test]
    fn text_comes_as_it_is_said_and_a_tool_parts_paragraphs() {
        let start = r#"{"type":"stream_event","event":{"type":"message_start"}}"#;
        let mut lines = Lines::default();
        let init = r#"{"type":"system","subtype":"init","model":"claude-x"}"#;
        assert_eq!(lines.read(init), None);
        assert_eq!(lines.model.as_deref(), Some("claude-x"));
        assert_eq!(lines.read(start), None);
        assert_eq!(lines.read(&delta("Look")), Some("Look".into()));
        assert_eq!(lines.read(&delta("ing")), Some("ing".into()));
        assert_eq!(lines.read(start), None);
        assert_eq!(lines.read(&delta("Done")), Some("\n\nDone".into()));
        assert_eq!(lines.read(r#"{"type":"result","result":"Done"}"#), None);
        assert_eq!(lines.over, Some(Ok(())));
        assert_eq!(lines.read("not json"), None);
    }

    #[test]
    fn a_failure_says_what_to_do() {
        let mut lines = Lines::default();
        lines.read(r#"{"type":"result","is_error":true,"result":"Not logged in - run /login"}"#);
        let why = lines.over.unwrap().unwrap_err();
        assert!(why.contains("claude auth login"), "{why}");
    }

    #[test]
    fn the_scratch_folder_goes_away() {
        let scratch = Scratch::new().unwrap();
        let path = scratch.0.clone();
        scratch.write("a", "b").unwrap();
        drop(scratch);
        assert!(!path.exists());
    }
}
