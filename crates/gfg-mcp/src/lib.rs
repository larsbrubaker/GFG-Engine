//! gfg-mcp: the Model Context Protocol server a developer's AI client connects to the running
//! game through. It knows nothing of the game: whoever embeds it (a game's app) supplies the tools
//! by implementing [`ToolDispatcher`], and this crate carries their calls and answers.
//!
//! - `tool`: what a tool is to the server: its descriptor, what a call answers ([`ToolResult`],
//!   made of [`Content`] blocks) and the [`ToolDispatcher`] trait.
//! - `protocol`: the JSON-RPC 2.0 core, [`McpServer`]: one message (or batch) in, at most one
//!   reply out ([`Outcome`]). It owns no socket, so a test or an in-process client drives it with
//!   plain strings.
//! - `base64`: the encoder an image block's bytes go through on their way into a reply.
//! - `http` (native only): the localhost listener, [`HttpListener`], which reads HTTP/1.1
//!   requests, refuses what a developer tool must refuse and hands each body to the server.
//!
//! Rules that span the files: the only dependency is `serde_json` and everything else is `std`,
//! so the crate builds for the browser (all of it but `http`, which needs sockets and threads);
//! a reply's keys are written in a fixed order, so the same call answers the same bytes; and
//! nothing a tool does, a panic included, may take the server down.

mod base64;
#[cfg(not(target_arch = "wasm32"))]
pub mod http;
pub mod protocol;
pub mod tool;

#[cfg(not(target_arch = "wasm32"))]
pub use http::{HttpConfig, HttpListener, DEFAULT_PORT};
pub use protocol::{McpServer, Outcome, ServerInfo, SUPPORTED_PROTOCOL_VERSIONS};
pub use tool::{Content, ToolDescriptor, ToolDispatcher, ToolResult};
