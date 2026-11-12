//! The protocol tests' fixtures: a dispatcher with one tool for each kind of answer a tool can
//! give (and a record of the calls it received), and helpers that send a server one message and
//! hand back its reply as JSON. Used by every file of the `protocol` test binary.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use xrpg_mcp::{McpServer, Outcome, ServerInfo, ToolDescriptor, ToolDispatcher, ToolResult};

/// The instructions the test server hands a client at `initialize`.
pub const INSTRUCTIONS: &str = "Call describe before you change anything.";

/// The bytes the `picture` tool answers with: a PNG file's first eight, enough to check that an
/// image's bytes arrive as they left.
pub const PICTURE_BYTES: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// What a panicking `explode` says.
pub const EXPLOSION: &str = "the fuse was lit";

/// One tool per kind of answer, and the calls received so far, in order.
#[derive(Default)]
pub struct TestTools {
    calls: Mutex<Vec<(String, Value)>>,
}

impl TestTools {
    /// Every call the dispatcher was asked to run: the tool's name and its arguments.
    pub fn calls(&self) -> Vec<(String, Value)> {
        self.calls
            .lock()
            .expect("no test panics holding it")
            .clone()
    }
}

impl ToolDispatcher for TestTools {
    fn tools(&self) -> Vec<ToolDescriptor> {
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
                "describe",
                "Answers with its own arguments, as JSON.",
                json!({ "type": "object" }),
            ),
            ToolDescriptor::new(
                "count",
                "Answers with a JSON array.",
                json!({ "type": "object" }),
            ),
            ToolDescriptor::new(
                "picture",
                "Answers with a caption and an image.",
                json!({ "type": "object" }),
            ),
            ToolDescriptor::new(
                "fail",
                "Always fails, with a reason.",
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
            "describe" => ToolResult::json(json!({ "zebra": 1, "arguments": arguments })),
            "count" => ToolResult::json(json!([1, 2, 3])),
            "picture" => ToolResult::text("A picture.").with_image_png(PICTURE_BYTES.to_vec()),
            "fail" => ToolResult::error("There is no tile at 4, 9."),
            "explode" => panic!("{EXPLOSION}"),
            other => ToolResult::error(format!("There is no tool named '{other}'.")),
        }
    }
}

/// A server named "test-game" 1.2.3 over a fresh [`TestTools`], which is returned too so a test
/// can read the calls it received.
pub fn server() -> (McpServer, Arc<TestTools>) {
    let tools = Arc::new(TestTools::default());
    let info = ServerInfo {
        name: "test-game".to_string(),
        version: "1.2.3".to_string(),
        instructions: INSTRUCTIONS.to_string(),
    };
    (McpServer::new(info, tools.clone()), tools)
}

/// The reply text `message` gets, which must be a reply.
pub fn reply_text(server: &McpServer, message: &Value) -> String {
    match server.handle_body(&message.to_string()) {
        Outcome::Reply(text) => text,
        other => panic!("{message} should be answered with a reply, got {other:?}"),
    }
}

/// The reply `message` gets, parsed.
pub fn reply(server: &McpServer, message: &Value) -> Value {
    let text = reply_text(server, message);
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("the reply {text} is JSON: {error}"))
}

/// The `result` of the reply to a request for `method` with `params`.
pub fn result(server: &McpServer, method: &str, params: Value) -> Value {
    let reply = reply(
        server,
        &json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }),
    );
    assert_eq!(reply.get("error"), None, "{method} should succeed");
    reply["result"].clone()
}

/// The `result` of a `tools/call` of `name` with `arguments`.
pub fn call(server: &McpServer, name: &str, arguments: Value) -> Value {
    result(
        server,
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    )
}

/// The `error` of the reply to `message`, which must be a JSON-RPC error reply: its code and
/// its message.
pub fn error(server: &McpServer, message: &Value) -> (i64, String) {
    let reply = reply(server, message);
    assert_eq!(reply.get("result"), None, "{message} should fail");
    let code = reply["error"]["code"]
        .as_i64()
        .unwrap_or_else(|| panic!("{reply} carries an error code"));
    let text = reply["error"]["message"]
        .as_str()
        .unwrap_or_else(|| panic!("{reply} carries an error message"));
    (code, text.to_string())
}
