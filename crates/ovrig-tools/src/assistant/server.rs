//! The app's MCP server, which serves the assistant's tools to Claude Code.
//!
//! It lives for one reply: it listens on this computer only, on a port the
//! system picks, and answers nobody without the key made for that reply.
//! The stage belongs to the thread that draws, so a tool call is handed to
//! it as a [`Call`] and the connection waits for the answer.
//!
//! <https://modelcontextprotocol.io/specification/2025-06-18/basic/transports>

use super::json::{obj, Json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

/// The server's name, which Claude Code puts before its tools'.
pub const NAME: &str = "ovrig";
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const MOST_BODY: usize = 8 << 20;
const MOST_HEAD: u64 = 64 << 10;

/// One tool call, for the thread that has the stage.
#[derive(Debug)]
pub struct Call {
    /// The tool.
    pub name: String,
    /// Its arguments.
    pub arguments: Json,
    /// Where the answer goes.
    pub answer: Sender<Answer>,
}

/// What a tool call came to.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// MCP content blocks.
    pub content: Vec<Json>,
    /// Whether the tool failed.
    pub failed: bool,
}

impl Answer {
    /// An answer in words.
    pub fn text(text: impl Into<String>) -> Answer {
        Answer {
            content: vec![obj([
                ("type", "text".into()),
                ("text", Json::Str(text.into())),
            ])],
            failed: false,
        }
    }

    /// Why the tool did not do it.
    pub fn failed(text: impl Into<String>) -> Answer {
        Answer {
            failed: true,
            ..Answer::text(text)
        }
    }
}

/// 256 bits nobody can guess, in hex. The standard library's hasher is
/// keyed from the system's random source.
pub fn secret() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::BuildHasher;
    (0..4u64)
        .map(|i| format!("{:016x}", RandomState::new().hash_one(i)))
        .collect()
}

/// A server for one reply. Dropping it stops it.
pub struct Server {
    at: SocketAddr,
    key: String,
    stop: Arc<AtomicBool>,
}

impl Server {
    /// Starts serving `tools` (MCP's tool descriptions). Calls go to
    /// `on_call`, which says whether anyone will answer.
    pub fn start(
        tools: Json,
        on_call: impl Fn(Call) -> bool + Clone + Send + 'static,
    ) -> std::io::Result<Server> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let server = Server {
            at: listener.local_addr()?,
            key: secret(),
            stop: Arc::default(),
        };
        let (key, stop, tools) = (server.key.clone(), server.stop.clone(), Arc::new(tools));
        std::thread::Builder::new()
            .name("ovrig-mcp".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let (key, stop, tools, on_call) =
                        (key.clone(), stop.clone(), tools.clone(), on_call.clone());
                    let _ = std::thread::Builder::new()
                        .name("ovrig-mcp-call".into())
                        .spawn(move || {
                            let _ = serve(stream, &key, &stop, &tools, &on_call);
                        });
                }
            })?;
        Ok(server)
    }

    /// Claude Code's `--mcp-config`.
    pub fn config(&self) -> Json {
        let server = obj([
            ("type", "http".into()),
            ("url", format!("http://{}/mcp", self.at).into()),
            (
                "headers",
                obj([("Authorization", format!("Bearer {}", self.key).into())]),
            ),
        ]);
        obj([("mcpServers", obj([(NAME, server)]))])
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes the listener, which then sees it is over.
        let _ = TcpStream::connect_timeout(&self.at, Duration::from_millis(200));
    }
}

/// Whether two keys are the same, in a time that does not tell where they
/// differ.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn respond(stream: &mut TcpStream, status: &str, body: Option<&Json>) -> std::io::Result<()> {
    let body = body.map(Json::to_string).unwrap_or_default();
    let text = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(text.as_bytes())?;
    stream.flush()
}

fn serve(
    mut stream: TcpStream,
    key: &str,
    stop: &AtomicBool,
    tools: &Json,
    on_call: &dyn Fn(Call) -> bool,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut head = reader.by_ref().take(MOST_HEAD);
    let mut request = String::new();
    head.read_line(&mut request)?;
    let (mut length, mut bearer, mut foreign) = (None, String::new(), false);
    loop {
        let mut line = String::new();
        if head.read_line(&mut line)? == 0 {
            return respond(&mut stream, "400 Bad Request", None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.parse::<usize>().ok(),
            "authorization" => bearer = value.strip_prefix("Bearer ").unwrap_or("").to_string(),
            // A web page has no business here, whatever it knows.
            "origin" => foreign = true,
            _ => {}
        }
    }
    // The body is read before any answer: closing on unread bytes resets
    // the connection, and the caller never sees why.
    let Some(length) = length.filter(|n| *n <= MOST_BODY) else {
        return respond(&mut stream, "405 Method Not Allowed", None);
    };
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    if foreign {
        return respond(&mut stream, "403 Forbidden", None);
    }
    if !same(&bearer, key) {
        return respond(&mut stream, "401 Unauthorized", None);
    }
    let mut words = request.split_whitespace();
    match (words.next(), words.next()) {
        (Some("POST"), Some("/mcp")) => {}
        (_, Some("/mcp")) => return respond(&mut stream, "405 Method Not Allowed", None),
        _ => return respond(&mut stream, "404 Not Found", None),
    }
    let message = std::str::from_utf8(&body)
        .map_err(|e| e.to_string())
        .and_then(Json::parse);
    let answer = match message {
        Err(why) => Some(error(Json::Null, -32700.0, &why)),
        Ok(Json::Arr(batch)) => {
            let answers: Vec<Json> = batch
                .iter()
                .filter_map(|m| handle(m, stop, tools, on_call))
                .collect();
            (!answers.is_empty()).then_some(Json::Arr(answers))
        }
        Ok(message) => handle(&message, stop, tools, on_call),
    };
    match answer {
        Some(answer) => respond(&mut stream, "200 OK", Some(&answer)),
        None => respond(&mut stream, "202 Accepted", None),
    }
}

fn error(id: Json, code: f64, message: &str) -> Json {
    obj([
        ("jsonrpc", "2.0".into()),
        ("id", id),
        (
            "error",
            obj([("code", code.into()), ("message", message.into())]),
        ),
    ])
}

/// The answer to one JSON-RPC message; none to a notification.
fn handle(
    message: &Json,
    stop: &AtomicBool,
    tools: &Json,
    on_call: &dyn Fn(Call) -> bool,
) -> Option<Json> {
    let id = message.get("id").clone();
    if id.is_null() {
        return None;
    }
    let params = message.get("params");
    let result = match message.get("method").str().unwrap_or_default() {
        "initialize" => {
            let asked = params.get("protocolVersion").str().unwrap_or_default();
            let version = VERSIONS
                .into_iter()
                .find(|v| *v == asked)
                .unwrap_or(VERSIONS[0]);
            obj([
                ("protocolVersion", version.into()),
                ("capabilities", obj([("tools", Json::Obj(Vec::new()))])),
                (
                    "serverInfo",
                    obj([
                        ("name", NAME.into()),
                        ("version", env!("CARGO_PKG_VERSION").into()),
                    ]),
                ),
            ])
        }
        "ping" => Json::Obj(Vec::new()),
        "tools/list" => obj([("tools", tools.clone())]),
        "tools/call" => {
            let answer = ask(params, stop, on_call);
            obj([
                ("content", answer.content.into()),
                ("isError", answer.failed.into()),
            ])
        }
        other => return Some(error(id, -32601.0, &format!("no method {other}"))),
    };
    Some(obj([
        ("jsonrpc", "2.0".into()),
        ("id", id),
        ("result", result),
    ]))
}

fn ask(params: &Json, stop: &AtomicBool, on_call: &dyn Fn(Call) -> bool) -> Answer {
    let (answer, answered) = channel();
    let sent = on_call(Call {
        name: params.get("name").str().unwrap_or_default().to_string(),
        arguments: params.get("arguments").clone(),
        answer,
    });
    while sent && !stop.load(Ordering::Relaxed) {
        match answered.recv_timeout(Duration::from_millis(200)) {
            Ok(answer) => return answer,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    Answer::failed("The reply was stopped; the tool did not run.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(server: &Server, key: &str, extra: &str, body: &str) -> String {
        let mut stream = TcpStream::connect(server.at).unwrap();
        let text = format!(
            "POST /mcp HTTP/1.1\r\nHost: x\r\nauthorization: Bearer {key}\r\n{extra}Content-Length: {}\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(text.as_bytes()).unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        out
    }

    fn echo() -> Server {
        Server::start(vec![obj([("name", "echo".into())])].into(), |call: Call| {
            let said = format!("{} {}", call.name, call.arguments);
            call.answer.send(Answer::text(said)).is_ok()
        })
        .unwrap()
    }

    #[test]
    fn a_call_with_the_key_reaches_the_tool() {
        let server = echo();
        let body = r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"echo","arguments":{"a":1}}}"#;
        let out = post(&server, &server.key, "", body);
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        let answer = Json::parse(out.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(answer.get("id").num(), Some(7.0));
        let said = answer.get("result").get("content").items()[0].get("text");
        assert_eq!(said.str(), Some("echo {\"a\":1}"));
    }

    #[test]
    fn nobody_else_is_answered() {
        let server = echo();
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        assert!(post(&server, "guess", "", body).starts_with("HTTP/1.1 401"));
        assert!(post(&server, "", "", body).starts_with("HTTP/1.1 401"));
        let page = post(
            &server,
            &server.key,
            "Origin: https://example.com\r\n",
            body,
        );
        assert!(page.starts_with("HTTP/1.1 403"));
        assert!(post(&server, &server.key, "", body).contains("echo"));
    }

    #[test]
    fn keys_differ() {
        let (a, b) = (secret(), secret());
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
    }

    #[test]
    fn a_call_nobody_takes_fails_and_a_notification_gets_no_answer() {
        let stop = AtomicBool::new(false);
        let call = Json::parse(r#"{"id":1,"method":"tools/call","params":{"name":"x"}}"#).unwrap();
        let answer = handle(&call, &stop, &Json::Null, &|_| false).unwrap();
        assert_eq!(answer.get("result").get("isError").bool(), Some(true));
        let note = Json::parse(r#"{"method":"notifications/initialized"}"#).unwrap();
        assert_eq!(handle(&note, &stop, &Json::Null, &|_| true), None);
    }
}
