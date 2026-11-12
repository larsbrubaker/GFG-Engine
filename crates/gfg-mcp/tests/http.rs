//! xrpg-mcp's HTTP tests: a real `HttpListener` on a free port, driven over real connections
//! by the raw client in `support` (which speaks HTTP by hand, so a test can send exactly the
//! request it means to, malformed ones included). `round_trip` covers what a well-behaved client
//! sees, `security` who is let in, `framing` the HTTP rules around a request (methods, paths,
//! lengths, limits), and `lifecycle` starting, stopping and surviving a panic.

#![cfg(not(target_arch = "wasm32"))]

#[path = "http/framing.rs"]
mod framing;
#[path = "http/lifecycle.rs"]
mod lifecycle;
#[path = "http/round_trip.rs"]
mod round_trip;
#[path = "http/security.rs"]
mod security;
#[path = "http/support.rs"]
mod support;
