//! Reading HTTP/1.1 requests off a connection: the request line and headers ([`RequestHead`]),
//! then exactly the body the head declared. Just enough of the protocol for MCP's POSTs, with
//! the two size limits a server needs before it trusts anything else in a request.
//!
//! [`RequestReader`] keeps what it read past one request for the next, so requests sent back to
//! back on a kept-alive connection are each read whole. It decides nothing: `rules` judges a
//! head, and `connection` chooses what to read and what to answer.

use std::io::{self, Read};

/// The most a request line and its headers may take; a longer head is answered 431.
pub(super) const MAX_HEAD_BYTES: usize = 64 * 1024;

/// The largest request body read; a longer one is answered 413 without being read. A tool call's
/// arguments can carry a file's worth of data, but nothing a developer tool is sent is larger.
pub(super) const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;

/// The blank line that ends a head.
const HEAD_END: &[u8] = b"\r\n\r\n";

/// A request's method, target and headers, as read before its body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RequestHead {
    pub(super) method: String,
    pub(super) target: String,
    /// The `x` of `HTTP/1.x`: 0 or 1. It decides whether the connection is kept by default.
    pub(super) minor_version: u8,
    /// Every header in arrival order, names as sent.
    headers: Vec<(String, String)>,
}

/// How a request says its body is framed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BodyFraming {
    /// No `Content-Length` and no `Transfer-Encoding`.
    Undeclared,
    /// `Content-Length`: this many bytes follow the head.
    Length(u64),
    /// A `Content-Length` that is not a length.
    Invalid,
    /// A `Transfer-Encoding` (chunked), which this server does not read.
    Encoded,
}

impl RequestHead {
    /// The header's value, its name matched without regard to case. A header sent more than once
    /// comes back as its values joined with commas (what repeating a header means in HTTP), so
    /// two `Host`s, two `Origin`s or two `Authorization`s can never pass a check that one of
    /// them alone would fail, and two `Content-Length`s are not a length.
    pub(super) fn header(&self, name: &str) -> Option<String> {
        let mut values = self
            .headers
            .iter()
            .filter(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str());
        let first = values.next()?;
        Some(values.fold(first.to_string(), |mut joined, value| {
            joined.push(',');
            joined.push_str(value);
            joined
        }))
    }

    /// The target's path: everything before a `?`.
    pub(super) fn path(&self) -> &str {
        self.target
            .split_once('?')
            .map_or(self.target.as_str(), |(path, _)| path)
    }

    pub(super) fn body_framing(&self) -> BodyFraming {
        if self.header("Transfer-Encoding").is_some() {
            return BodyFraming::Encoded;
        }
        match self.header("Content-Length") {
            None => BodyFraming::Undeclared,
            Some(value) => {
                // Digits only: `str::parse` would also take a leading `+`, which is not a length.
                if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                    BodyFraming::Invalid
                } else {
                    // Digits too many for a `u64` are a length all the same, past any limit.
                    BodyFraming::Length(value.parse().unwrap_or(u64::MAX))
                }
            }
        }
    }

    /// Whether bytes may follow this head that belong to it: a connection can only be reused
    /// once they have been read.
    pub(super) fn declares_body(&self) -> bool {
        !matches!(
            self.body_framing(),
            BodyFraming::Undeclared | BodyFraming::Length(0)
        )
    }

    /// Whether the client wants the connection kept after this request: HTTP/1.1 keeps it unless
    /// told `Connection: close`; HTTP/1.0 closes it unless told `Connection: keep-alive`.
    pub(super) fn keep_alive(&self) -> bool {
        let connection = self.header("Connection").unwrap_or_default();
        let says = |token: &str| {
            connection
                .split(',')
                .any(|option| option.trim().eq_ignore_ascii_case(token))
        };
        if says("close") {
            false
        } else if self.minor_version == 0 {
            says("keep-alive")
        } else {
            true
        }
    }

    /// Whether the client is holding its body back until told to send it (`Expect:
    /// 100-continue`), as some do for a large one.
    pub(super) fn expects_continue(&self) -> bool {
        self.header("Expect")
            .is_some_and(|expect| expect.eq_ignore_ascii_case("100-continue"))
    }
}

/// Why a request head could not be read.
#[derive(Debug)]
pub(super) enum HeadError {
    /// The head ran past [`MAX_HEAD_BYTES`] (431).
    TooLarge,
    /// Not an HTTP/1.x request (400).
    Malformed,
    /// The connection failed, went quiet past its read timeout, or closed mid-head. Which of
    /// them it was changes nothing: there is no one left to answer.
    Disconnected,
}

/// Reads one connection's requests in sequence.
pub(super) struct RequestReader<S> {
    stream: S,
    /// Bytes read from the stream and not yet claimed by a head or a body.
    buffer: Vec<u8>,
}

impl<S: Read> RequestReader<S> {
    pub(super) fn new(stream: S) -> Self {
        Self {
            stream,
            buffer: Vec::new(),
        }
    }

    /// The next request's head, or `None` when the client closed the connection between
    /// requests (the ordinary end of a kept-alive connection).
    pub(super) fn read_head(&mut self) -> Result<Option<RequestHead>, HeadError> {
        let mut chunk = [0u8; 4096];
        loop {
            // A client may end a request with a stray empty line; it is not part of the next one.
            let stray = self
                .buffer
                .iter()
                .take_while(|byte| matches!(byte, b'\r' | b'\n'))
                .count();
            self.buffer.drain(..stray);

            if let Some(end) = find(&self.buffer, HEAD_END) {
                if end > MAX_HEAD_BYTES {
                    return Err(HeadError::TooLarge);
                }
                let head = parse_head(&self.buffer[..end]).ok_or(HeadError::Malformed)?;
                self.buffer.drain(..end + HEAD_END.len());
                return Ok(Some(head));
            }
            // A head within the limit has ended within this many bytes, however the client's
            // writes happened to split it.
            if self.buffer.len() >= MAX_HEAD_BYTES + HEAD_END.len() {
                return Err(HeadError::TooLarge);
            }
            let read = self
                .stream
                .read(&mut chunk)
                .map_err(|_| HeadError::Disconnected)?;
            if read == 0 {
                return if self.buffer.is_empty() {
                    Ok(None)
                } else {
                    Err(HeadError::Disconnected)
                };
            }
            self.buffer.extend_from_slice(&chunk[..read]);
        }
    }

    /// The `length` bytes of body that follow the head just read. The body grows as its bytes
    /// arrive, so a client that declares a large body and sends none of it costs no memory.
    pub(super) fn read_body(&mut self, length: u64) -> io::Result<Vec<u8>> {
        let wanted = usize::try_from(length).map_err(|_| io::ErrorKind::InvalidInput)?;
        let buffered = wanted.min(self.buffer.len());
        let mut body: Vec<u8> = self.buffer.drain(..buffered).collect();
        let missing = (wanted - buffered) as u64;
        if missing > 0 {
            let read = (&mut self.stream).take(missing).read_to_end(&mut body)?;
            if (read as u64) < missing {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
        Ok(body)
    }
}

/// Where `needle` first starts in `haystack`.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// The head in `bytes` (its lines, without the blank line that ended it), or `None` when it is
/// not an HTTP/1.x request.
fn parse_head(bytes: &[u8]) -> Option<RequestHead> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.split("\r\n");
    let mut request_line = lines.next()?.split(' ');
    let method = request_line.next()?;
    let target = request_line.next()?;
    let version = request_line.next()?;
    if request_line.next().is_some() || method.is_empty() || target.is_empty() {
        return None;
    }
    let minor_version = match version {
        "HTTP/1.1" => 1,
        "HTTP/1.0" => 0,
        _ => return None,
    };
    let mut headers = Vec::new();
    for line in lines {
        let (name, value) = line.split_once(':')?;
        // A name with a space in it is no header: it is also how a folded continuation line (a
        // way to hide a header from one reader and show it to another) fails to parse.
        if name.is_empty()
            || name
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
        {
            return None;
        }
        headers.push((name.to_string(), value.trim().to_string()));
    }
    Some(RequestHead {
        method: method.to_string(),
        target: target.to_string(),
        minor_version,
        headers,
    })
}
