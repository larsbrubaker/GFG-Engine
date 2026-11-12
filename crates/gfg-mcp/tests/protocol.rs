//! xrpg-mcp's protocol tests: what `McpServer::handle_body` answers a client, message by
//! message, with no socket involved. `support` holds the dispatcher the tests call and the
//! helpers that send it messages; `initialize` covers the handshake and version negotiation,
//! `tools` the tool list and every kind of tool answer, `messages` the JSON-RPC rules around
//! them (ids, notifications, errors, batches).

#[path = "protocol/initialize.rs"]
mod initialize;
#[path = "protocol/messages.rs"]
mod messages;
#[path = "protocol/support.rs"]
mod support;
#[path = "protocol/tools.rs"]
mod tools;
