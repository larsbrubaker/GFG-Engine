//! The MCP server's localhost HTTP listener: MCP's "Streamable HTTP" transport in its smallest
//! form, where every POST to `/mcp` is answered with one `application/json` body and there is no
//! server-sent stream. Native only: a browser page cannot listen on a port.
//!
//! [`HttpListener::start`] binds 127.0.0.1 (never 0.0.0.0: nothing off this machine may reach
//! the tools) and accepts on a background thread; each connection then gets a thread of its own,
//! since a tool call may block for as long as the game takes to answer it and must not hold up
//! another client. The files under `http/`:
//!
//! - `request`: reading a request's head and body off a socket, within the size limits.
//! - `rules`: which requests are served at all (`Host`, `Origin`, the token, the path, the method).
//! - `connection`: one connection's requests in sequence, each handed to the crate's `McpServer`.
//! - `response`: a reply and how it is written.
//!
//! Stopping is prompt and does not wait on clients: the accept thread ends and releases the port,
//! idle connections are told to close, and a tool call already running is left to deliver its
//! answer. From then on a request arriving on a connection that was already open is answered 503.

mod connection;
mod request;
mod response;
mod rules;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::protocol::McpServer;

/// The port the game's MCP server listens on unless told otherwise.
pub const DEFAULT_PORT: u16 = 47800;

/// How often the accept thread looks for a new connection and for the order to stop. It bounds
/// both how long a new connection waits to be picked up and how long stopping takes; requests on
/// a connection already open do not wait on it.
const ACCEPT_POLL: Duration = Duration::from_millis(10);

/// How long a connection may stay silent, between requests or in the middle of one, before it is
/// dropped: a client that opens a socket and goes quiet must not hold a thread for ever. A tool
/// call may run for as long as it likes; this only times the client.
const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// Where to listen and whom to let in.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpConfig {
    /// The port on 127.0.0.1 to bind; 0 takes any free port ([`HttpListener::port`] says which).
    pub port: u16,
    /// When set, every request must carry `Authorization: Bearer <token>`.
    pub token: Option<String>,
}

impl Default for HttpConfig {
    /// [`DEFAULT_PORT`], no token.
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            token: None,
        }
    }
}

impl fmt::Debug for HttpConfig {
    /// The token is a secret, and a config is the kind of value that ends up in a log: only
    /// whether there is one is shown.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpConfig")
            .field("port", &self.port)
            .field("token", &self.token.as_ref().map(|_| "<set>"))
            .finish()
    }
}

/// What the accept thread, every connection thread and the listener's owner share.
struct Shared {
    server: Arc<McpServer>,
    token: Option<String>,
    /// How long a connection may stay silent: [`READ_TIMEOUT`], except in the tests that wait
    /// one out.
    read_timeout: Duration,
    /// Set once, by stopping: the accept thread ends, and no further request is served.
    stopping: AtomicBool,
    /// A handle to every open connection by its number, so stopping can tell each to close.
    connections: Mutex<HashMap<u64, TcpStream>>,
}

impl Shared {
    /// The open connections. A connection thread that panicked while holding the lock leaves the
    /// map itself whole (an insert or a remove either happened or did not), so it is still used.
    fn connections(&self) -> MutexGuard<'_, HashMap<u64, TcpStream>> {
        self.connections
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The running endpoint, `http://127.0.0.1:<port>/mcp`. It serves until stopped or dropped.
pub struct HttpListener {
    port: u16,
    shared: Arc<Shared>,
    /// The accept thread; `None` once it has been joined.
    accept: Option<JoinHandle<()>>,
}

impl HttpListener {
    /// Binds 127.0.0.1:port (loopback only, never 0.0.0.0) and serves on background threads.
    /// Fails when the port cannot be bound (most often: it is in use) or the token is one no
    /// request could carry.
    pub fn start(server: Arc<McpServer>, config: HttpConfig) -> io::Result<HttpListener> {
        Self::start_with_read_timeout(server, config, READ_TIMEOUT)
    }

    /// [`Self::start`] with the silence a connection is allowed chosen by the caller, so a test
    /// can watch a quiet connection being dropped without waiting half a minute for it.
    fn start_with_read_timeout(
        server: Arc<McpServer>,
        config: HttpConfig,
        read_timeout: Duration,
    ) -> io::Result<HttpListener> {
        if let Some(token) = &config.token {
            // An empty token would look like protection and be none, and one with a space or a
            // control character can never arrive intact in a header: both are mistakes in the
            // caller's configuration, better refused now than found as requests that all fail.
            if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_graphic()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the MCP token must be one or more visible ASCII characters with no spaces \
                     (use no token at all to serve without one)",
                ));
            }
        }
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, config.port)))?;
        let port = listener.local_addr()?.port();
        // The accept thread polls, so that stopping never depends on a connection arriving.
        listener.set_nonblocking(true)?;
        let shared = Arc::new(Shared {
            server,
            token: config.token,
            read_timeout,
            stopping: AtomicBool::new(false),
            connections: Mutex::new(HashMap::new()),
        });
        let accept_shared = Arc::clone(&shared);
        let accept = std::thread::Builder::new()
            .name("xrpg-mcp-accept".to_string())
            .spawn(move || accept_loop(&listener, &accept_shared))?;
        Ok(HttpListener {
            port,
            shared,
            accept: Some(accept),
        })
    }

    /// The bound port: the configured one, or the free port taken when that was 0.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// `http://127.0.0.1:<port>/mcp`: the address a client's configuration names.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}{}", self.port, rules::ENDPOINT_PATH)
    }

    /// Stops accepting and joins the accept thread; also done on Drop. When this returns the port
    /// is free again. It does not wait for connections: idle ones are told to close, and a tool
    /// call already running still delivers its answer.
    pub fn stop(self) {
        // Dropping is stopping: `Drop` does the work, so a listener that is merely let go of
        // stops the same way.
        drop(self);
    }

    fn shut_down(&mut self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        if let Some(accept) = self.accept.take() {
            // Joining fails only when the accept thread panicked, and then it has ended (and
            // let go of the port) all the same.
            let _ = accept.join();
        }
        // Only the reading side is shut: a connection waiting for its next request sees the end
        // of input and closes, while one in the middle of a tool call can still write its reply.
        // A connection whose socket will not shut is left to its read timeout.
        for stream in self.shared.connections().values() {
            let _ = stream.shutdown(Shutdown::Read);
        }
    }
}

impl Drop for HttpListener {
    fn drop(&mut self) {
        self.shut_down();
    }
}

impl fmt::Debug for HttpListener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpListener")
            .field("url", &self.url())
            .finish_non_exhaustive()
    }
}

/// Accepts connections until told to stop; the port is released when this returns and the
/// listening socket with it.
fn accept_loop(listener: &TcpListener, shared: &Arc<Shared>) {
    let mut next_id = 0u64;
    while !shared.stopping.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, peer)) => {
                // The socket is bound to loopback, so the peer always is loopback; the check
                // costs nothing and holds even if the binding is ever changed by mistake.
                if peer.ip().is_loopback() {
                    spawn_connection(stream, next_id, shared);
                    next_id += 1;
                }
            }
            // Nobody is waiting (the usual case), or one arriving connection failed before it
            // could be taken: neither is a reason to stop listening. Look again after a pause.
            Err(_) => std::thread::sleep(ACCEPT_POLL),
        }
    }
}

/// Gives `stream` a thread of its own. A connection that cannot be set up is dropped, which
/// closes it: the client sees the failure and may try again.
fn spawn_connection(stream: TcpStream, id: u64, shared: &Arc<Shared>) {
    // A socket accepted from a polling listener is itself non-blocking on some platforms, and a
    // connection thread is written to wait for its client.
    if stream.set_nonblocking(false).is_err() {
        return;
    }
    let Ok(handle) = stream.try_clone() else {
        return;
    };
    shared.connections().insert(id, handle);
    let registration = Registration {
        id,
        shared: Arc::clone(shared),
    };
    // The registration moves into the thread and is dropped when the thread ends, however it
    // ends; if the thread cannot be started at all, the closure is dropped unrun, and the
    // registration with it.
    let _ = std::thread::Builder::new()
        .name("xrpg-mcp-connection".to_string())
        .spawn(move || registration.serve(&stream));
}

/// One connection's entry in [`Shared::connections`], removed when its thread ends, even by a
/// panic: a panic unwinds one connection's thread and nothing else, and the listener goes on.
struct Registration {
    id: u64,
    shared: Arc<Shared>,
}

impl Registration {
    fn serve(&self, stream: &TcpStream) {
        connection::serve(stream, &self.shared);
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.shared.connections().remove(&self.id);
    }
}
