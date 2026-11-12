//! The HTTP tests' fixtures: a listener over a small set of tools ([`start`] and its variants),
//! a request written out by hand ([`Request`]), and a client that sends bytes down one connection
//! and reads replies back ([`Client`]). Nothing here knows HTTP better than the tests need: a
//! reply is a status line, headers and `Content-Length` bytes. Used by every file of the `http`
//! test binary.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use xrpg_mcp::{
    HttpConfig, HttpListener, McpServer, ServerInfo, ToolDescriptor, ToolDispatcher, ToolResult,
};

/// How long a test waits for the server before it fails instead of hanging.
pub const PATIENCE: Duration = Duration::from_secs(10);

/// A `ping` request and the reply it gets, as bodies.
pub const PING: &str = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}";
pub const PONG: &str = "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}";

/// The body of a JSON-RPC request.
pub fn rpc(id: u64, method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

/// The body of a `tools/call` request.
pub fn tool_call(id: u64, name: &str, arguments: Value) -> String {
    rpc(
        id,
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    )
}

/// The tools the test listener serves: `echo` answers its text, `wait` blocks until the test
/// lets it go, `explode` panics. It records the calls it received.
#[derive(Default)]
pub struct TestTools {
    calls: Mutex<Vec<(String, Value)>>,
    gate: Mutex<Gate>,
    gate_changed: Condvar,
    /// Whether listing the tools panics: a failure outside any tool call.
    broken_list: bool,
}

/// Where `wait` calls stand.
#[derive(Default)]
struct Gate {
    /// How many `wait` calls have begun.
    waiting: usize,
    /// Whether `wait` calls may return.
    open: bool,
}

impl TestTools {
    /// Tools whose list cannot be read.
    pub fn with_a_broken_list() -> Self {
        Self {
            broken_list: true,
            ..Self::default()
        }
    }

    /// Every call received so far: the tool's name and its arguments.
    pub fn calls(&self) -> Vec<(String, Value)> {
        self.calls
            .lock()
            .expect("no test panics holding it")
            .clone()
    }

    /// Blocks until a `wait` call is running inside the dispatcher.
    pub fn until_a_call_waits(&self) {
        let gate = self.gate.lock().expect("no test panics holding it");
        let (_gate, timeout) = self
            .gate_changed
            .wait_timeout_while(gate, PATIENCE, |gate| gate.waiting == 0)
            .expect("no test panics holding it");
        assert!(!timeout.timed_out(), "no wait call arrived in {PATIENCE:?}");
    }

    /// Lets every `wait` call, running or yet to come, return.
    pub fn release_waiting_calls(&self) {
        self.gate.lock().expect("no test panics holding it").open = true;
        self.gate_changed.notify_all();
    }
}

impl ToolDispatcher for TestTools {
    fn tools(&self) -> Vec<ToolDescriptor> {
        assert!(!self.broken_list, "the tool list is broken");
        vec![
            ToolDescriptor::new(
                "echo",
                "Answers with the text it was given.",
                json!({
                    "type": "object",
                    "properties": { "text": { "type": "string" } },
                    "required": ["text"],
                }),
            ),
            ToolDescriptor::new(
                "wait",
                "Answers once the test lets it.",
                json!({ "type": "object" }),
            ),
            ToolDescriptor::new("explode", "Panics.", json!({ "type": "object" })),
        ]
    }

    fn call(&self, name: &str, arguments: Value) -> ToolResult {
        self.calls
            .lock()
            .expect("no test panics holding it")
            .push((name.to_string(), arguments.clone()));
        match name {
            "echo" => ToolResult::text(arguments["text"].as_str().unwrap_or_default()),
            "wait" => {
                let mut gate = self.gate.lock().expect("no test panics holding it");
                gate.waiting += 1;
                self.gate_changed.notify_all();
                let (_gate, timeout) = self
                    .gate_changed
                    .wait_timeout_while(gate, PATIENCE, |gate| !gate.open)
                    .expect("no test panics holding it");
                if timeout.timed_out() {
                    ToolResult::error("The test never let the call go.")
                } else {
                    ToolResult::text("waited")
                }
            }
            "explode" => panic!("the tool blew up"),
            other => ToolResult::error(format!("There is no tool named '{other}'.")),
        }
    }
}

/// A running listener and the tools behind it.
pub struct Fixture {
    pub listener: HttpListener,
    pub tools: Arc<TestTools>,
}

impl Fixture {
    pub fn port(&self) -> u16 {
        self.listener.port()
    }
}

/// A server named "test-game" over `tools`.
pub fn server_over(tools: Arc<TestTools>) -> Arc<McpServer> {
    let info = ServerInfo {
        name: "test-game".to_string(),
        version: "1.2.3".to_string(),
        instructions: "Call echo.".to_string(),
    };
    Arc::new(McpServer::new(info, tools))
}

/// A listener on a free port with no token.
pub fn start() -> Fixture {
    start_serving(TestTools::default(), None)
}

/// A listener on a free port that asks for `token`.
pub fn start_with_token(token: &str) -> Fixture {
    start_serving(TestTools::default(), Some(token))
}

/// A listener on a free port over `tools`.
pub fn start_serving(tools: TestTools, token: Option<&str>) -> Fixture {
    let tools = Arc::new(tools);
    let config = HttpConfig {
        port: 0,
        token: token.map(str::to_string),
    };
    let listener = HttpListener::start(server_over(tools.clone()), config)
        .expect("a listener starts on a free port");
    Fixture { listener, tools }
}

/// One request, written out header by header.
#[derive(Clone)]
pub struct Request {
    method: String,
    target: String,
    version: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    /// A request with no body, carrying the `Host` a client of the listener on `port` sends.
    pub fn new(method: &str, target: &str, port: u16) -> Self {
        Self {
            method: method.to_string(),
            target: target.to_string(),
            version: "HTTP/1.1".to_string(),
            headers: vec![("Host".to_string(), format!("127.0.0.1:{port}"))],
            body: Vec::new(),
        }
    }

    /// A POST of the JSON `body` to `/mcp`, as an MCP client sends it.
    pub fn post(port: u16, body: &str) -> Self {
        Self::new("POST", "/mcp", port)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .body(body.as_bytes())
    }

    /// Sets the header, replacing one of the same name.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self = self.without(name);
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Removes the header.
    pub fn without(mut self, name: &str) -> Self {
        self.headers
            .retain(|(header, _)| !header.eq_ignore_ascii_case(name));
        self
    }

    /// Sets the body and the `Content-Length` that describes it.
    pub fn body(mut self, body: &[u8]) -> Self {
        self.body = body.to_vec();
        self.header("Content-Length", &body.len().to_string())
    }

    /// Speaks an older HTTP: "HTTP/1.0".
    pub fn version(mut self, version: &str) -> Self {
        self.version = version.to_string();
        self
    }

    /// The request line and headers, up to and including the blank line.
    pub fn head_bytes(&self) -> Vec<u8> {
        let mut head = format!("{} {} {}\r\n", self.method, self.target, self.version);
        for (name, value) in &self.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        head.into_bytes()
    }

    /// The whole request as it goes down the wire.
    pub fn bytes(&self) -> Vec<u8> {
        let mut bytes = self.head_bytes();
        bytes.extend_from_slice(&self.body);
        bytes
    }
}

/// One reply as read off the wire.
#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    /// The header's value, its name matched without regard to case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn text(&self) -> String {
        String::from_utf8(self.body.clone()).expect("the reply's body is text")
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|error| panic!("the reply's body {:?} is JSON: {error}", self.text()))
    }
}

/// One connection to the listener.
pub struct Client {
    stream: TcpStream,
    /// Bytes read and not yet claimed by a reply.
    unread: Vec<u8>,
}

impl Client {
    pub fn connect(port: u16) -> Self {
        let stream = TcpStream::connect(("127.0.0.1", port)).expect("the listener accepts");
        stream
            .set_read_timeout(Some(PATIENCE))
            .expect("a read timeout can be set");
        stream
            .set_write_timeout(Some(PATIENCE))
            .expect("a write timeout can be set");
        Self {
            stream,
            unread: Vec::new(),
        }
    }

    /// Sends bytes exactly as given.
    pub fn write(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).expect("the request is sent");
    }

    /// Sends the request and reads its reply.
    pub fn send(&mut self, request: &Request) -> Reply {
        self.write(&request.bytes());
        self.read_reply()
    }

    /// Sends the request on a connection the server may have closed: `None` when it had, at
    /// the sending or before a whole reply came back.
    pub fn try_send(&mut self, request: &Request) -> Option<Reply> {
        self.stream.write_all(&request.bytes()).ok()?;
        self.try_read_reply(true)
    }

    /// The next reply, which the server must send.
    pub fn read_reply(&mut self) -> Reply {
        self.try_read_reply(true)
            .expect("the server answers instead of closing the connection")
    }

    /// The next reply to a HEAD request: its status and headers, with no body after them
    /// whatever length they declare.
    pub fn read_reply_head(&mut self) -> Reply {
        self.try_read_reply(false)
            .expect("the server answers instead of closing the connection")
    }

    /// Whether the server has closed the connection with nothing more sent. Fails if it is
    /// still open after [`PATIENCE`].
    pub fn is_closed(&mut self) -> bool {
        self.unread.is_empty() && !self.fill()
    }

    fn try_read_reply(&mut self, with_body: bool) -> Option<Reply> {
        let head_end = loop {
            if let Some(end) = self
                .unread
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
            {
                break end;
            }
            if !self.fill() {
                return None;
            }
        };
        let head =
            String::from_utf8(self.unread[..head_end].to_vec()).expect("a reply's head is text");
        self.unread.drain(..head_end + 4);
        let mut lines = head.split("\r\n");
        let status_line = lines.next().expect("a reply starts with a status line");
        let mut parts = status_line.splitn(3, ' ');
        assert_eq!(
            parts.next(),
            Some("HTTP/1.1"),
            "status line {status_line:?}"
        );
        let status = parts
            .next()
            .and_then(|status| status.parse().ok())
            .unwrap_or_else(|| panic!("status line {status_line:?} carries a status"));
        let headers: Vec<(String, String)> = lines
            .map(|line| {
                let (name, value) = line
                    .split_once(": ")
                    .unwrap_or_else(|| panic!("header line {line:?} is `name: value`"));
                (name.to_string(), value.to_string())
            })
            .collect();
        let mut reply = Reply {
            status,
            headers,
            body: Vec::new(),
        };
        let length: usize = reply.header("Content-Length").map_or(0, |length| {
            length.parse().expect("Content-Length is a number")
        });
        if with_body {
            while self.unread.len() < length {
                if !self.fill() {
                    return None;
                }
            }
            reply.body = self.unread.drain(..length).collect();
        }
        Some(reply)
    }

    /// Reads more of what the server sent into `unread`; `false` when the server has closed the
    /// connection. Fails if the server does neither within [`PATIENCE`].
    fn fill(&mut self) -> bool {
        let mut chunk = [0u8; 16 * 1024];
        match self.stream.read(&mut chunk) {
            Ok(0) => false,
            Ok(read) => {
                self.unread.extend_from_slice(&chunk[..read]);
                true
            }
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::ConnectionReset
                        | ErrorKind::ConnectionAborted
                        | ErrorKind::BrokenPipe
                ) =>
            {
                false
            }
            Err(error) => panic!("the server neither answered nor closed the connection: {error}"),
        }
    }
}

/// Sends one request on a connection of its own and reads the reply.
pub fn exchange(port: u16, request: &Request) -> Reply {
    Client::connect(port).send(request)
}
