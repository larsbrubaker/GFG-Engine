//! An HTTP reply and how it is written: status, headers, one body with its length. `rules` and
//! `connection` build these; `connection` writes them. A refusal's body is one plain sentence
//! naming the rule that refused the request, since a developer staring at a failed connection
//! reads it before anything else.

use std::io::{self, Write};

/// One reply: its status, the headers particular to it (the length and the connection's fate
/// are added as it is written), and its body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Response {
    pub(super) status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    /// Whether the body is described (its type, its length) but not sent: the reply to a HEAD.
    head_only: bool,
}

impl Response {
    /// A reply with no body.
    pub(super) fn empty(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
            head_only: false,
        }
    }

    /// A reply whose body is a sentence for a person: a refusal and its reason.
    pub(super) fn text(status: u16, message: impl Into<String>) -> Self {
        let mut body = message.into().into_bytes();
        body.push(b'\n');
        Self {
            status,
            headers: vec![("Content-Type", "text/plain; charset=utf-8".to_string())],
            body,
            head_only: false,
        }
    }

    /// A JSON-RPC reply: 200 with the JSON as its whole body.
    pub(super) fn json(body: String) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type", "application/json".to_string())],
            body: body.into_bytes(),
            head_only: false,
        }
    }

    pub(super) fn with_header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.push((name, value.to_string()));
        self
    }

    /// The reply as a HEAD request is answered: the same head, length included, and no body
    /// after it. A client reads nothing past the head of such a reply, so a body sent anyway
    /// would be taken for the start of the next one.
    pub(super) fn without_body(mut self) -> Self {
        self.head_only = true;
        self
    }

    /// Writes the reply in one piece, saying whether the connection stays open after it.
    pub(super) fn write_to(&self, out: &mut impl Write, keep_alive: bool) -> io::Result<()> {
        let mut head = format!(
            "HTTP/1.1 {} {}\r\n",
            self.status,
            reason_phrase(self.status)
        );
        for (name, value) in &self.headers {
            head.push_str(name);
            head.push_str(": ");
            head.push_str(value);
            head.push_str("\r\n");
        }
        // A 204 is defined as having no body, and so carries no length either.
        if self.status != 204 {
            head.push_str(&format!("Content-Length: {}\r\n", self.body.len()));
        }
        head.push_str(if keep_alive {
            "Connection: keep-alive\r\n\r\n"
        } else {
            "Connection: close\r\n\r\n"
        });
        // Head and body leave in one write, so a small reply is one packet and the client never
        // waits on a second.
        let mut bytes = head.into_bytes();
        if !self.head_only {
            bytes.extend_from_slice(&self.body);
        }
        out.write_all(&bytes)?;
        out.flush()
    }
}

/// The reason phrase for the statuses this server answers.
fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Content Too Large",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "Unknown",
    }
}
