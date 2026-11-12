//! Tests of the listener's private parts: the tables of what `rules` lets in, how `request`
//! reads heads and bodies from a byte stream, the bytes `response` writes, and (the one thing
//! here that needs a socket) a silent connection being dropped, which only a listener started
//! with a short read timeout can show in reasonable time. What a real client sees over a real
//! connection is otherwise tested in `tests/http/`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::request::{BodyFraming, HeadError, RequestHead, RequestReader, MAX_HEAD_BYTES};
use super::response::Response;
use super::rules::{admit, bearer_matches, constant_time_eq, is_local_authority, is_local_origin};
use super::{HttpConfig, HttpListener};
use crate::{McpServer, ServerInfo, ToolDescriptor, ToolDispatcher, ToolResult};

/// The head of the request `text` holds, which must be a whole, well-formed one.
fn head(text: &str) -> RequestHead {
    match RequestReader::new(text.as_bytes()).read_head() {
        Ok(Some(head)) => head,
        other => panic!("{text:?} should read as a request head, got {other:?}"),
    }
}

/// The status `rules::admit` answers the request `text` holds, or 0 when it is let through.
fn admitted_status(text: &str, token: Option<&str>) -> u16 {
    match admit(&head(text), token) {
        Ok(()) => 0,
        Err(refusal) => refusal.status,
    }
}

fn written(response: &Response, keep_alive: bool) -> String {
    let mut bytes = Vec::new();
    response
        .write_to(&mut bytes, keep_alive)
        .expect("writing to a Vec cannot fail");
    String::from_utf8(bytes).expect("a reply's bytes are text")
}

#[test]
fn host_header_must_name_this_machine() {
    for host in [
        "127.0.0.1",
        "127.0.0.1:47800",
        "localhost",
        "localhost:1",
        "LocalHost:8080",
        "[::1]",
        "[::1]:47800",
    ] {
        assert!(is_local_authority(host), "{host:?} names this machine");
    }
    for host in [
        "",
        "example.com",
        "example.com:47800",
        "127.0.0.1.example.com",
        "localhost.example.com",
        "localhost:",
        "localhost:99999",
        "localhost:8a",
        "localhost:80@example.com",
        "localhost/",
        "127.0.0.2",
        "0.0.0.0:47800",
        "::1",
        "[::2]",
        "127.0.0.1:47800,example.com",
    ] {
        assert!(!is_local_authority(host), "{host:?} is not this machine");
    }
}

#[test]
fn origin_must_be_a_plain_http_page_on_this_machine() {
    for origin in [
        "http://localhost",
        "http://localhost:3000",
        "http://127.0.0.1:5173",
        "http://[::1]:8080",
        "HTTP://LOCALHOST:3000",
    ] {
        assert!(is_local_origin(origin), "{origin:?} is a local page");
    }
    for origin in [
        "",
        "null",
        "localhost",
        "http://",
        "https://localhost:3000",
        "http://example.com",
        "http://localhost.example.com",
        "http://localhost:3000/",
        "http://user@localhost",
        "http://localhost:3000,http://example.com",
        "file://",
        "http:/\u{00e9}/localhost",
    ] {
        assert!(!is_local_origin(origin), "{origin:?} is not a local page");
    }
}

#[test]
fn bearer_token_must_match_exactly() {
    for authorization in ["Bearer secret", "bearer secret", "BEARER  secret"] {
        assert!(
            bearer_matches(Some(authorization), "secret"),
            "{authorization:?} carries the token"
        );
    }
    assert!(!bearer_matches(None, "secret"));
    for authorization in [
        "",
        "secret",
        "Bearer",
        "Bearer ",
        "Bearer secre",
        "Bearer secrets",
        "Bearer Secret",
        "Basic secret",
        "Bearer secret,Bearer secret",
    ] {
        assert!(
            !bearer_matches(Some(authorization), "secret"),
            "{authorization:?} does not carry the token"
        );
    }
}

#[test]
fn constant_time_eq_agrees_with_equality() {
    assert!(constant_time_eq(b"", b""));
    assert!(constant_time_eq(b"token", b"token"));
    assert!(!constant_time_eq(b"token", b"tokem"));
    assert!(!constant_time_eq(b"xoken", b"token"));
    assert!(!constant_time_eq(b"token", b"toke"));
    assert!(!constant_time_eq(b"", b"t"));
}

#[test]
fn a_page_is_refused_as_a_page_before_its_token_path_or_method_is_looked_at() {
    // Everything about this request is wrong; the answer names only the first check it failed.
    let foreign_host =
        "DELETE /nowhere HTTP/1.1\r\nHost: example.com\r\nOrigin: http://example.com\r\n\r\n";
    assert_eq!(admitted_status(foreign_host, Some("secret")), 403);
    let foreign_origin =
        "DELETE /nowhere HTTP/1.1\r\nHost: localhost\r\nOrigin: http://example.com\r\n\r\n";
    assert_eq!(admitted_status(foreign_origin, Some("secret")), 403);
    let no_token = "DELETE /nowhere HTTP/1.1\r\nHost: localhost\r\n\r\n";
    assert_eq!(admitted_status(no_token, Some("secret")), 401);
    let wrong_path =
        "DELETE /nowhere HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer secret\r\n\r\n";
    assert_eq!(admitted_status(wrong_path, Some("secret")), 404);
    let wrong_method =
        "DELETE /mcp HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer secret\r\n\r\n";
    assert_eq!(admitted_status(wrong_method, Some("secret")), 405);
    let served = "POST /mcp HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer secret\r\n\r\n";
    assert_eq!(admitted_status(served, Some("secret")), 0);
}

#[test]
fn a_request_without_a_host_header_is_refused() {
    assert_eq!(admitted_status("POST /mcp HTTP/1.1\r\n\r\n", None), 403);
}

#[test]
fn a_second_host_or_origin_header_cannot_hide_behind_a_good_one() {
    let two_hosts = "POST /mcp HTTP/1.1\r\nHost: localhost\r\nHost: example.com\r\n\r\n";
    assert_eq!(admitted_status(two_hosts, None), 403);
    let two_origins = "POST /mcp HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost\r\nOrigin: http://example.com\r\n\r\n";
    assert_eq!(admitted_status(two_origins, None), 403);
}

#[test]
fn the_endpoint_path_ignores_a_query_but_nothing_else() {
    let with_query = "POST /mcp?session=1 HTTP/1.1\r\nHost: localhost\r\n\r\n";
    assert_eq!(admitted_status(with_query, None), 0);
    for target in [
        "/",
        "/mcp/",
        "/mcp/extra",
        "/MCP",
        "*",
        "http://localhost/mcp",
    ] {
        let request = format!("POST {target} HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert_eq!(admitted_status(&request, None), 404, "target {target:?}");
    }
}

#[test]
fn reads_requests_sent_back_to_back_one_at_a_time() {
    let bytes = b"POST /mcp HTTP/1.1\r\nHost: localhost\r\nContent-Length: 5\r\n\r\nfirst\
POST /mcp HTTP/1.1\r\nHost: localhost\r\nContent-Length: 6\r\n\r\nsecond";
    let mut reader = RequestReader::new(bytes.as_slice());

    let first = reader.read_head().expect("first head").expect("a request");
    assert_eq!(first.body_framing(), BodyFraming::Length(5));
    assert_eq!(reader.read_body(5).expect("first body"), b"first");

    let second = reader.read_head().expect("second head").expect("a request");
    assert_eq!(second.body_framing(), BodyFraming::Length(6));
    assert_eq!(reader.read_body(6).expect("second body"), b"second");

    assert!(matches!(reader.read_head(), Ok(None)));
}

#[test]
fn a_stray_empty_line_before_a_request_is_not_part_of_it() {
    let parsed = head("\r\n\r\nGET /mcp HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert_eq!(parsed.method, "GET");
    assert_eq!(parsed.target, "/mcp");
}

#[test]
fn a_connection_closed_between_requests_is_the_end_and_mid_head_is_an_error() {
    assert!(matches!(
        RequestReader::new(b"".as_slice()).read_head(),
        Ok(None)
    ));
    assert!(matches!(
        RequestReader::new(b"POST /mcp HTTP/1.1\r\nHost: loc".as_slice()).read_head(),
        Err(HeadError::Disconnected)
    ));
}

#[test]
fn a_body_cut_short_is_an_error() {
    let bytes = b"POST /mcp HTTP/1.1\r\nHost: localhost\r\nContent-Length: 10\r\n\r\nshort";
    let mut reader = RequestReader::new(bytes.as_slice());
    reader.read_head().expect("head").expect("a request");
    assert!(reader.read_body(10).is_err());
}

#[test]
fn a_head_up_to_the_limit_is_read_and_one_byte_more_is_too_large() {
    let line = "POST /mcp HTTP/1.1\r\nHost: localhost\r\nX-Padding: ";
    let fits = format!("{line}{}\r\n\r\n", "a".repeat(MAX_HEAD_BYTES - line.len()));
    assert_eq!(fits.len(), MAX_HEAD_BYTES + 4);
    assert!(matches!(
        RequestReader::new(fits.as_bytes()).read_head(),
        Ok(Some(_))
    ));

    let over = format!(
        "{line}{}\r\n\r\n",
        "a".repeat(MAX_HEAD_BYTES - line.len() + 1)
    );
    assert!(matches!(
        RequestReader::new(over.as_bytes()).read_head(),
        Err(HeadError::TooLarge)
    ));
}

#[test]
fn a_head_that_never_ends_is_too_large_once_past_the_limit() {
    let endless = "a".repeat(MAX_HEAD_BYTES * 2);
    assert!(matches!(
        RequestReader::new(endless.as_bytes()).read_head(),
        Err(HeadError::TooLarge)
    ));
}

#[test]
fn what_is_not_an_http_1_request_is_malformed() {
    for text in [
        "GET /mcp\r\n\r\n",
        "GET /mcp HTTP/2.0\r\n\r\n",
        "GET /mcp HTTP/1.1 extra\r\n\r\n",
        "GET  /mcp HTTP/1.1\r\n\r\n",
        " GET /mcp HTTP/1.1\r\n\r\n",
        "POST /mcp HTTP/1.1\r\nNoColon\r\n\r\n",
        "POST /mcp HTTP/1.1\r\n: no name\r\n\r\n",
        "POST /mcp HTTP/1.1\r\nBad Name: x\r\n\r\n",
        "POST /mcp HTTP/1.1\r\nHost: localhost\r\n folded: continuation\r\n\r\n",
    ] {
        assert!(
            matches!(
                RequestReader::new(text.as_bytes()).read_head(),
                Err(HeadError::Malformed)
            ),
            "{text:?} should be malformed"
        );
    }
    let not_text = b"POST /mcp HTTP/1.1\r\nHost: \xff\xfe\r\n\r\n";
    assert!(matches!(
        RequestReader::new(not_text.as_slice()).read_head(),
        Err(HeadError::Malformed)
    ));
}

#[test]
fn header_names_match_without_case_and_repeats_join_with_commas() {
    let parsed =
        head("POST /mcp HTTP/1.1\r\nhOsT:   localhost:1  \r\nAccept: a\r\naccept: b\r\n\r\n");
    assert_eq!(parsed.header("Host").as_deref(), Some("localhost:1"));
    assert_eq!(parsed.header("ACCEPT").as_deref(), Some("a,b"));
    assert_eq!(parsed.header("Origin"), None);
}

#[test]
fn body_framing_comes_from_the_headers() {
    let framing = |headers: &str| {
        head(&format!(
            "POST /mcp HTTP/1.1\r\nHost: localhost\r\n{headers}\r\n"
        ))
        .body_framing()
    };
    assert_eq!(framing(""), BodyFraming::Undeclared);
    assert_eq!(framing("Content-Length: 0\r\n"), BodyFraming::Length(0));
    assert_eq!(framing("Content-Length:  12 \r\n"), BodyFraming::Length(12));
    assert_eq!(
        framing("Content-Length: 99999999999999999999999999\r\n"),
        BodyFraming::Length(u64::MAX)
    );
    assert_eq!(framing("Content-Length: +5\r\n"), BodyFraming::Invalid);
    assert_eq!(framing("Content-Length: -5\r\n"), BodyFraming::Invalid);
    assert_eq!(framing("Content-Length: five\r\n"), BodyFraming::Invalid);
    assert_eq!(framing("Content-Length:\r\n"), BodyFraming::Invalid);
    assert_eq!(
        framing("Content-Length: 5\r\nContent-Length: 5\r\n"),
        BodyFraming::Invalid
    );
    assert_eq!(
        framing("Transfer-Encoding: chunked\r\n"),
        BodyFraming::Encoded
    );
    assert_eq!(
        framing("Content-Length: 5\r\nTransfer-Encoding: chunked\r\n"),
        BodyFraming::Encoded
    );
}

#[test]
fn a_request_declares_a_body_unless_it_has_no_length_or_a_zero_one() {
    let declares = |headers: &str| {
        head(&format!(
            "GET /mcp HTTP/1.1\r\nHost: localhost\r\n{headers}\r\n"
        ))
        .declares_body()
    };
    assert!(!declares(""));
    assert!(!declares("Content-Length: 0\r\n"));
    assert!(declares("Content-Length: 1\r\n"));
    assert!(declares("Content-Length: nonsense\r\n"));
    assert!(declares("Transfer-Encoding: chunked\r\n"));
}

#[test]
fn keep_alive_follows_the_http_version_and_the_connection_header() {
    let keeps = |version: &str, headers: &str| {
        head(&format!(
            "POST /mcp {version}\r\nHost: localhost\r\n{headers}\r\n"
        ))
        .keep_alive()
    };
    assert!(keeps("HTTP/1.1", ""));
    assert!(keeps("HTTP/1.1", "Connection: keep-alive\r\n"));
    assert!(!keeps("HTTP/1.1", "Connection: close\r\n"));
    assert!(!keeps("HTTP/1.1", "Connection: Keep-Alive, Close\r\n"));
    assert!(!keeps("HTTP/1.0", ""));
    assert!(keeps("HTTP/1.0", "Connection: Keep-Alive\r\n"));
    assert!(!keeps("HTTP/1.0", "Connection: close\r\n"));
}

#[test]
fn expect_continue_is_recognised_without_case() {
    assert!(
        head("POST /mcp HTTP/1.1\r\nHost: localhost\r\nExpect: 100-Continue\r\n\r\n")
            .expects_continue()
    );
    assert!(!head("POST /mcp HTTP/1.1\r\nHost: localhost\r\n\r\n").expects_continue());
}

#[test]
fn a_json_reply_is_written_with_its_type_length_and_connection() {
    assert_eq!(
        written(&Response::json("{\"ok\":true}".to_string()), true),
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: keep-alive\r\n\r\n{\"ok\":true}"
    );
}

#[test]
fn a_refusal_is_written_as_one_plain_text_line() {
    assert_eq!(
        written(
            &Response::text(401, "Refused.").with_header("WWW-Authenticate", "Bearer"),
            false
        ),
        "HTTP/1.1 401 Unauthorized\r\nContent-Type: text/plain; charset=utf-8\r\nWWW-Authenticate: Bearer\r\nContent-Length: 9\r\nConnection: close\r\n\r\nRefused.\n"
    );
}

#[test]
fn an_accepted_reply_has_a_zero_length_and_a_no_content_reply_has_none() {
    assert_eq!(
        written(&Response::empty(202), true),
        "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: keep-alive\r\n\r\n"
    );
    assert_eq!(
        written(&Response::empty(204), true),
        "HTTP/1.1 204 No Content\r\nConnection: keep-alive\r\n\r\n"
    );
}

/// A dispatcher with nothing to offer: the tests below never get as far as a tool.
struct NoTools;

impl ToolDispatcher for NoTools {
    fn tools(&self) -> Vec<ToolDescriptor> {
        Vec::new()
    }

    fn call(&self, name: &str, _arguments: Value) -> ToolResult {
        ToolResult::error(format!("There is no tool named '{name}'."))
    }
}

/// The silence the listener below allows a connection.
const SHORT_READ_TIMEOUT: Duration = Duration::from_millis(300);

/// A listener on a free port that drops a connection silent for [`SHORT_READ_TIMEOUT`].
fn impatient_listener() -> HttpListener {
    let info = ServerInfo {
        name: "impatient".to_string(),
        version: "1".to_string(),
        instructions: String::new(),
    };
    let server = Arc::new(McpServer::new(info, Arc::new(NoTools)));
    let config = HttpConfig {
        port: 0,
        token: None,
    };
    HttpListener::start_with_read_timeout(server, config, SHORT_READ_TIMEOUT)
        .expect("a listener starts on a free port")
}

/// Sends `opening` and then nothing, and returns everything the server sent before it closed
/// the connection, with how long that took. Fails if the server has not closed it in ten
/// seconds.
fn silence_after(listener: &HttpListener, opening: &[u8]) -> (Vec<u8>, Duration) {
    let mut stream = TcpStream::connect(("127.0.0.1", listener.port())).expect("connects");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a read timeout can be set");
    stream.write_all(opening).expect("the opening is sent");
    let started = Instant::now();
    let mut received = Vec::new();
    stream
        .read_to_end(&mut received)
        .expect("the server closes a silent connection well within ten seconds");
    (received, started.elapsed())
}

#[test]
fn a_connection_that_sends_nothing_is_closed_after_the_read_timeout() {
    let listener = impatient_listener();
    let (received, waited) = silence_after(&listener, b"");
    assert!(
        received.is_empty(),
        "nothing was asked, nothing is answered"
    );
    assert!(
        waited >= SHORT_READ_TIMEOUT / 2,
        "the connection was given time to speak, not closed at once (closed after {waited:?})"
    );
}

#[test]
fn a_connection_that_goes_silent_mid_request_is_closed_after_the_read_timeout() {
    let listener = impatient_listener();
    let (received, waited) = silence_after(&listener, b"POST /mcp HTTP/1.1\r\nHost: 127.0");
    assert!(received.is_empty(), "half a request is not answered");
    assert!(
        waited >= SHORT_READ_TIMEOUT / 2,
        "the connection was given time to finish, not closed at once (closed after {waited:?})"
    );
}

#[test]
fn a_reply_to_head_keeps_its_headers_and_length_but_sends_no_body() {
    assert_eq!(
        written(&Response::text(405, "POST only.").without_body(), true),
        "HTTP/1.1 405 Method Not Allowed\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: 11\r\nConnection: keep-alive\r\n\r\n"
    );
}
