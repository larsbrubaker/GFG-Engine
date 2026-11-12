//! One connection's life: read a request, answer it, and again until the client is done.
//!
//! Each connection has a thread of its own (`super::spawn_connection`), which runs [`serve`].
//! `request` reads, `rules` decides whether a request is served at all, the crate's `McpServer`
//! answers the ones that are, and `response` writes. What is decided here is everything between:
//! how a request's body must be framed, when the connection can carry another request, and how
//! to close it so that the client still gets to read why it was refused.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::request::{
    BodyFraming, HeadError, RequestHead, RequestReader, MAX_BODY_BYTES, MAX_HEAD_BYTES,
};
use super::response::Response;
use super::{rules, Shared};
use crate::protocol::Outcome;

/// How long one write of a reply may stall on a client that has stopped reading.
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a closing connection waits for the client to finish reading and hang up.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

/// What a request is answered, and whether the connection is fit to carry another afterwards:
/// it is not when part of the request may still be on its way.
struct Reply {
    response: Response,
    reusable: bool,
}

/// Both come wrapped the way [`answer`] returns them: it has no reply only when there is no
/// client left to give one to.
impl Reply {
    fn reusable(response: Response) -> Option<Self> {
        Some(Self {
            response,
            reusable: true,
        })
    }

    fn closing(response: Response) -> Option<Self> {
        Some(Self {
            response,
            reusable: false,
        })
    }
}

/// Serves requests on `stream` in sequence until the client closes it, asks for it to be closed,
/// goes quiet for the listener's read timeout, or sends something that leaves the connection
/// unusable. Past this point a failure to read or write has no one left to tell: the client is
/// gone.
pub(super) fn serve(stream: &TcpStream, shared: &Shared) {
    // Without its timeouts a connection is a thread any silent client can hold, so it is not
    // served at all.
    if stream.set_read_timeout(Some(shared.read_timeout)).is_err()
        || stream.set_write_timeout(Some(WRITE_TIMEOUT)).is_err()
    {
        return;
    }
    // Replies are small and each is one write: sending them at once, instead of waiting to fill
    // a packet, is only a matter of speed, so failing to ask for it is no reason to stop.
    let _ = stream.set_nodelay(true);

    let mut reader = RequestReader::new(stream);
    loop {
        let head = match reader.read_head() {
            Ok(Some(head)) => head,
            Ok(None) | Err(HeadError::Disconnected) => return,
            Err(HeadError::TooLarge) => {
                let refusal = Response::text(
                    431,
                    format!(
                        "The request's headers are larger than the {} KiB this server reads.",
                        MAX_HEAD_BYTES / 1024
                    ),
                );
                return send_and_close(stream, &refusal);
            }
            Err(HeadError::Malformed) => {
                let refusal = Response::text(400, "This is not an HTTP/1.1 request.");
                return send_and_close(stream, &refusal);
            }
        };
        let Some(reply) = answer(&mut reader, stream, &head, shared) else {
            return;
        };
        let response = if head.method == "HEAD" {
            reply.response.without_body()
        } else {
            reply.response
        };
        let keep_alive =
            reply.reusable && head.keep_alive() && !shared.stopping.load(Ordering::SeqCst);
        if !keep_alive {
            return send_and_close(stream, &response);
        }
        let mut out = stream;
        if response.write_to(&mut out, true).is_err() {
            return;
        }
    }
}

/// The reply to the request `head` begins, reading its body when it is to be served. `None` when
/// the client went away before the request was whole.
fn answer(
    reader: &mut RequestReader<&TcpStream>,
    stream: &TcpStream,
    head: &RequestHead,
    shared: &Shared,
) -> Option<Reply> {
    // A connection opened before the listener stopped can still deliver a request after it.
    if shared.stopping.load(Ordering::SeqCst) {
        return Reply::closing(Response::text(503, "The MCP server has stopped."));
    }
    if let Err(refusal) = rules::admit(head, shared.token.as_deref()) {
        // The body of a refused request is never read, so the connection can only go on when
        // the request had none.
        return Some(Reply {
            response: refusal,
            reusable: !head.declares_body(),
        });
    }
    let length = match head.body_framing() {
        BodyFraming::Length(length) if length <= MAX_BODY_BYTES => length,
        BodyFraming::Length(_) => {
            return Reply::closing(Response::text(
                413,
                format!(
                    "The request body is larger than the {} MiB this server reads.",
                    MAX_BODY_BYTES / (1024 * 1024)
                ),
            ))
        }
        BodyFraming::Undeclared => {
            return Reply::closing(Response::text(
                411,
                "A POST to the MCP endpoint needs a Content-Length header.",
            ))
        }
        BodyFraming::Invalid => {
            return Reply::closing(Response::text(
                400,
                "The Content-Length header is not a length.",
            ))
        }
        BodyFraming::Encoded => {
            return Reply::closing(Response::text(
                501,
                "This server reads a request body by its Content-Length only, not by a \
                 Transfer-Encoding.",
            ))
        }
    };
    if head.expects_continue() {
        let mut out = stream;
        out.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").ok()?;
        out.flush().ok()?;
    }
    let body = reader.read_body(length).ok()?;
    let Ok(body) = std::str::from_utf8(&body) else {
        return Reply::reusable(Response::text(400, "The request body is not UTF-8 text."));
    };
    // The server already turns a panicking tool into a reply. This guard is for whatever else
    // can panic while a request is answered (the application listing its tools, say): the
    // client is told, and only this connection ends.
    match catch_unwind(AssertUnwindSafe(|| shared.server.handle_body(body))) {
        Ok(Outcome::Reply(json)) => Reply::reusable(Response::json(json)),
        Ok(Outcome::Accepted) => Reply::reusable(Response::empty(202)),
        Ok(Outcome::BadRequest(reason)) => Reply::reusable(Response::text(400, reason)),
        Err(_) => Reply::closing(Response::text(
            500,
            "The server panicked while answering this request and did not finish it; it is \
             still running.",
        )),
    }
}

/// Writes the connection's last reply and closes it in a way that lets the client read that
/// reply. Closing a socket that still holds unread bytes (the body of a request refused on its
/// head) resets the connection, and a reset can discard the reply before the client has read it,
/// leaving a developer with "connection reset" where the reason for the refusal should be. So:
/// say the reply is over, then take and drop what the client is still sending until it hangs up
/// or [`CLOSE_WAIT`] passes.
fn send_and_close(stream: &TcpStream, response: &Response) {
    let mut out = stream;
    if response.write_to(&mut out, false).is_err() || stream.shutdown(Shutdown::Write).is_err() {
        return;
    }
    let deadline = Instant::now() + CLOSE_WAIT;
    let mut unread = [0u8; 8192];
    let mut input = stream;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_read_timeout(Some(left)).is_err() {
            return;
        }
        match input.read(&mut unread) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
    }
}
