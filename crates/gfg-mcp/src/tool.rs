//! What a tool is to the server: its descriptor (an entry of `tools/list`), what a call answers
//! ([`ToolResult`], made of [`Content`] blocks) and [`ToolDispatcher`], the one trait the embedding
//! application implements to supply its tools. `protocol` serves these over JSON-RPC and is the
//! only reader of their wire forms (`to_json`); `base64` encodes an image block's bytes.

use serde_json::{Map, Value};

use crate::base64;

/// One tool as `tools/list` shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolDescriptor {
    /// The name a `tools/call` asks for.
    pub name: String,
    /// What the tool does, written for the model that will decide whether to call it.
    pub description: String,
    /// The JSON Schema of the call's `arguments`: an object schema (`"type": "object"`).
    pub input_schema: Value,
}

impl ToolDescriptor {
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: Value,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            input_schema,
        }
    }

    /// The tool's entry in a `tools/list` reply: `name`, `description`, `inputSchema`, in that
    /// order.
    pub(crate) fn to_json(&self) -> Value {
        let mut entry = Map::new();
        entry.insert("name".into(), Value::String(self.name.clone()));
        entry.insert(
            "description".into(),
            Value::String(self.description.clone()),
        );
        entry.insert("inputSchema".into(), self.input_schema.clone());
        Value::Object(entry)
    }
}

/// One block of a tool's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Text(String),
    /// An image's encoded file bytes (a PNG's, say) and their MIME type. The bytes are base64 in
    /// the reply; here they are raw.
    Image {
        data: Vec<u8>,
        mime_type: String,
    },
}

impl Content {
    /// The block as a `tools/call` result's `content` array holds it.
    pub(crate) fn to_json(&self) -> Value {
        let mut block = Map::new();
        match self {
            Content::Text(text) => {
                block.insert("type".into(), Value::String("text".into()));
                block.insert("text".into(), Value::String(text.clone()));
            }
            Content::Image { data, mime_type } => {
                block.insert("type".into(), Value::String("image".into()));
                block.insert("data".into(), Value::String(base64::encode(data)));
                block.insert("mimeType".into(), Value::String(mime_type.clone()));
            }
        }
        Value::Object(block)
    }
}

/// What one tool call answers.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolResult {
    /// The blocks the model reads, in order.
    pub content: Vec<Content>,
    /// The same answer as data, for a client that reads fields instead of text. The protocol
    /// allows only a JSON object here, so any other value stays out of the reply.
    pub structured: Option<Value>,
    /// Whether the call failed in a way the model should read and act on.
    pub is_error: bool,
}

impl ToolResult {
    /// A reply of one text block.
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            content: vec![Content::Text(text.into())],
            structured: None,
            is_error: false,
        }
    }

    /// A JSON reply: one text block holding `value` pretty-printed, and, when `value` is an
    /// object, the same value as `structuredContent`.
    pub fn json(value: Value) -> Self {
        // `Value`'s alternate `Display` is its pretty-printed form, and cannot fail.
        let text = format!("{value:#}");
        Self {
            content: vec![Content::Text(text)],
            structured: value.is_object().then_some(value),
            is_error: false,
        }
    }

    /// A tool-level failure the model should read and act on (`isError: true`), not a protocol
    /// error: the call was understood, and this is what went wrong with it.
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            content: vec![Content::Text(message.into())],
            structured: None,
            is_error: true,
        }
    }

    /// Appends a PNG image block (base64 in the wire form, `mimeType` `image/png`).
    pub fn with_image_png(mut self, png: Vec<u8>) -> Self {
        self.content.push(Content::Image {
            data: png,
            mime_type: "image/png".into(),
        });
        self
    }

    /// The `result` of a `tools/call` reply: `content`, then `structuredContent` when there is an
    /// object to send, then `isError`.
    pub(crate) fn to_json(&self) -> Value {
        let mut result = Map::new();
        result.insert(
            "content".into(),
            Value::Array(self.content.iter().map(Content::to_json).collect()),
        );
        if let Some(structured @ Value::Object(_)) = &self.structured {
            result.insert("structuredContent".into(), structured.clone());
        }
        result.insert("isError".into(), Value::Bool(self.is_error));
        Value::Object(result)
    }
}

/// The tools a server offers and the way to run one. The embedding application implements this;
/// the server asks it afresh on every `tools/list` and `tools/call`, so the set may change while
/// the server runs.
///
/// Both methods are called on whichever thread is answering the request (over HTTP, that
/// connection's own thread), and two clients' requests can arrive at once: an implementation that
/// must run its tools on one thread hands the call over and blocks here for the answer.
pub trait ToolDispatcher: Send + Sync {
    /// Every tool, in the order `tools/list` shows them.
    fn tools(&self) -> Vec<ToolDescriptor>;

    /// Runs one tool call to completion; called on a listener worker thread and may block.
    /// `arguments` is always a JSON object (`{}` when the call sent none). An unknown name is
    /// the dispatcher's to report ([`ToolResult::error`]).
    fn call(&self, name: &str, arguments: Value) -> ToolResult;
}
