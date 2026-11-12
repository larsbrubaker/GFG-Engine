//! The MCP server's JSON-RPC 2.0 core: one message (or batch) in, at most one reply out.
//!
//! [`McpServer`] answers the four methods a tools-only server needs (`initialize`, `ping`,
//! `tools/list`, `tools/call`) and keeps no state between messages, so every transport gives the
//! same answers: `http` hands it each POST's body, and a test or an in-process client calls
//! [`McpServer::handle_body`] with a string. The tools themselves come from `tool`'s
//! [`ToolDispatcher`], asked afresh on every request.
//!
//! Two kinds of failure are kept apart. A message this server cannot read at all is
//! [`Outcome::BadRequest`]: the transport's to refuse. A request it can read but not serve (an
//! unknown method, bad params) is a JSON-RPC error reply. A tool that fails, panics included, is
//! neither: it is a normal reply whose result says `isError`, because the model that made the
//! call is the one who can act on it.

use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::tool::{ToolDescriptor, ToolDispatcher, ToolResult};

/// The protocol revisions `initialize` accepts, oldest first. A client asking for one of these
/// gets it back; any other gets the newest, which it may then refuse.
pub const SUPPORTED_PROTOCOL_VERSIONS: [&str; 4] =
    ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];

/// What a client that asked for a revision this server does not know is offered instead.
const NEWEST_PROTOCOL_VERSION: &str =
    SUPPORTED_PROTOCOL_VERSIONS[SUPPORTED_PROTOCOL_VERSIONS.len() - 1];

/// JSON-RPC's "invalid request": used for a batch member that is not a JSON-RPC 2.0 message.
const INVALID_REQUEST: i64 = -32600;
/// JSON-RPC's "method not found".
const METHOD_NOT_FOUND: i64 = -32601;
/// JSON-RPC's "invalid params".
const INVALID_PARAMS: i64 = -32602;

/// What `initialize` tells a client about the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerInfo {
    pub name: String,
    pub version: String,
    /// How to use the server's tools, in words for the model: sent once, at `initialize`.
    pub instructions: String,
}

/// What one message (or batch) comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The JSON-RPC reply to send back, as JSON text.
    Reply(String),
    /// A notification or a client's response: nothing to answer (HTTP 202).
    Accepted,
    /// Not a JSON-RPC 2.0 message, with the reason in words (HTTP 400).
    BadRequest(String),
}

/// The server: who it says it is and where its tools come from.
pub struct McpServer {
    info: ServerInfo,
    dispatcher: Arc<dyn ToolDispatcher>,
}

/// A request this server read but will not serve: a JSON-RPC error reply's code and message.
struct RpcError {
    code: i64,
    message: String,
}

/// What one JSON-RPC message comes to, before it is known whether it travelled alone or in a
/// batch (the two report an unreadable message differently).
enum Answer {
    Reply(Value),
    /// A notification or a client's response.
    Nothing,
    /// Not a JSON-RPC 2.0 message, and why.
    Invalid(String),
}

impl McpServer {
    pub fn new(info: ServerInfo, dispatcher: Arc<dyn ToolDispatcher>) -> Self {
        Self { info, dispatcher }
    }

    /// One JSON-RPC message (or batch array) in, at most one reply out. A `tools/call` runs to
    /// completion before this returns.
    pub fn handle_body(&self, body: &str) -> Outcome {
        // A body that is not JSON is `BadRequest`, not a -32700 "parse error" reply. Over MCP's
        // Streamable HTTP transport a POST the server cannot accept is answered with an HTTP
        // error status; a JSON-RPC error would travel in a 200, telling the client's HTTP layer
        // the POST went through when nothing in it was read.
        let message: Value = match serde_json::from_str(body) {
            Ok(message) => message,
            Err(error) => {
                return Outcome::BadRequest(format!("The request body is not JSON: {error}."))
            }
        };
        match message {
            Value::Array(members) => self.handle_batch(&members),
            single => match self.answer(&single) {
                Answer::Reply(reply) => Outcome::Reply(reply.to_string()),
                Answer::Nothing => Outcome::Accepted,
                Answer::Invalid(reason) => Outcome::BadRequest(reason),
            },
        }
    }

    /// A batch answers with the array of its members' replies, in order, or with nothing when it
    /// held only notifications and responses. A member that is not a JSON-RPC message gets an
    /// "invalid request" error in its place, so the members beside it are still answered: one
    /// HTTP status could not speak for each of them.
    fn handle_batch(&self, members: &[Value]) -> Outcome {
        if members.is_empty() {
            return Outcome::BadRequest("The request body is an empty batch.".to_string());
        }
        let mut replies = Vec::new();
        for member in members {
            match self.answer(member) {
                Answer::Reply(reply) => replies.push(reply),
                Answer::Nothing => {}
                Answer::Invalid(reason) => {
                    // The reply names the member's id when it had a usable one, so the client
                    // can tell which of its messages was refused.
                    let id = member
                        .get("id")
                        .filter(|id| id.is_string() || id.is_number())
                        .cloned()
                        .unwrap_or(Value::Null);
                    replies.push(error_reply(
                        id,
                        RpcError {
                            code: INVALID_REQUEST,
                            message: reason,
                        },
                    ));
                }
            }
        }
        if replies.is_empty() {
            Outcome::Accepted
        } else {
            Outcome::Reply(Value::Array(replies).to_string())
        }
    }

    fn answer(&self, message: &Value) -> Answer {
        let Some(object) = message.as_object() else {
            return Answer::Invalid("A JSON-RPC message must be a JSON object.".to_string());
        };
        if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Answer::Invalid(
                "A JSON-RPC message must carry \"jsonrpc\": \"2.0\".".to_string(),
            );
        }
        let id = object.get("id");
        if id.is_some_and(|id| !(id.is_string() || id.is_number() || id.is_null())) {
            return Answer::Invalid("A JSON-RPC id must be a string or a number.".to_string());
        }
        let Some(method) = object.get("method") else {
            // No method: a response from the client, which has an id (null when it answers a
            // message it could not read) and a result or an error. This server asks the client
            // nothing, so there is nothing to do with one but accept it.
            let is_response =
                id.is_some() && (object.contains_key("result") || object.contains_key("error"));
            return if is_response {
                Answer::Nothing
            } else {
                Answer::Invalid(
                    "A JSON-RPC message must be a request (with a method) or a response (with \
                     an id and a result or an error)."
                        .to_string(),
                )
            };
        };
        let Some(method) = method.as_str() else {
            return Answer::Invalid("A JSON-RPC method must be a string.".to_string());
        };
        let id = match id {
            // A notification (`notifications/initialized`, `notifications/cancelled`, ...).
            // Whatever its method, it is never run: a tool's answer would have nowhere to go.
            None => return Answer::Nothing,
            Some(Value::Null) => {
                return Answer::Invalid("A request's id must not be null.".to_string())
            }
            Some(id) => id.clone(),
        };
        let params = object.get("params");
        let result = match method {
            "initialize" => Ok(self.initialize_result(params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(self.tools_list_result()),
            "tools/call" => self.call_tool(params),
            other => Err(RpcError {
                code: METHOD_NOT_FOUND,
                message: format!("The method '{other}' is not available on this server."),
            }),
        };
        Answer::Reply(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => error_reply(id, error),
        })
    }

    fn initialize_result(&self, params: Option<&Value>) -> Value {
        let requested = params
            .and_then(|params| params.get("protocolVersion"))
            .and_then(Value::as_str);
        let version = requested
            .filter(|version| SUPPORTED_PROTOCOL_VERSIONS.contains(version))
            .unwrap_or(NEWEST_PROTOCOL_VERSION);
        json!({
            "protocolVersion": version,
            // The tool set can change while the server runs, but only between requests: there is
            // no stream to announce a change on, so a client is told not to expect one.
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": self.info.name, "version": self.info.version },
            "instructions": self.info.instructions,
        })
    }

    /// Every tool in one reply: a developer tool set is small enough to need no pages.
    fn tools_list_result(&self) -> Value {
        let tools: Vec<Value> = self
            .dispatcher
            .tools()
            .iter()
            .map(ToolDescriptor::to_json)
            .collect();
        json!({ "tools": tools })
    }

    fn call_tool(&self, params: Option<&Value>) -> Result<Value, RpcError> {
        let invalid = |message: &str| RpcError {
            code: INVALID_PARAMS,
            message: message.to_string(),
        };
        let name = params
            .and_then(|params| params.get("name"))
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("tools/call needs params.name: the tool's name, a string."))?;
        let arguments = match params.and_then(|params| params.get("arguments")) {
            None | Some(Value::Null) => Value::Object(Map::new()),
            Some(arguments @ Value::Object(_)) => arguments.clone(),
            Some(_) => return Err(invalid("tools/call's params.arguments must be an object.")),
        };
        // A tool that panics must not take the server (or, over HTTP, its connection) with it.
        // Nothing of this server's own is touched inside the call, so nothing of its own can be
        // left half-changed by the unwind; the dispatcher's state is the dispatcher's to keep
        // sound. Where a panic aborts instead of unwinding (the browser build) there is nothing
        // to catch, and the page's own handling takes over.
        let result = catch_unwind(AssertUnwindSafe(|| self.dispatcher.call(name, arguments)))
            .unwrap_or_else(|payload| {
                ToolResult::error(format!(
                    "The tool '{name}' panicked and did not finish: {}. The server is still \
                     running.",
                    panic_message(payload.as_ref())
                ))
            });
        Ok(result.to_json())
    }
}

/// A JSON-RPC error reply to the request `id` named.
fn error_reply(id: Value, error: RpcError) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": error.code, "message": error.message },
    })
}

/// What a panic said: `panic!`'s message is a `&str` or a `String`; anything else was raised
/// with a value of the panicking code's own.
fn panic_message(payload: &(dyn Any + Send)) -> &str {
    if let Some(message) = payload.downcast_ref::<&str>() {
        message
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message
    } else {
        "no message"
    }
}
