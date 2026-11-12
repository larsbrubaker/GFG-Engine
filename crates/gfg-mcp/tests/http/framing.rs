//! The HTTP rules around a request: the one endpoint and the one method it answers, how a body
//! must be framed, and the size limits. Part of the `http` test binary; `support` supplies the
//! listener and the client.

use crate::support::{exchange, start, Client, Request, PING, PONG};

/// The body limit the listener documents: 32 MiB.
const BODY_LIMIT: usize = 32 * 1024 * 1024;

#[test]
fn get_is_answered_405_allowing_post() {
    let game = start();
    let port = game.port();
    let reply = exchange(
        port,
        &Request::new("GET", "/mcp", port).header("Accept", "text/event-stream"),
    );
    assert_eq!(reply.status, 405);
    assert_eq!(reply.header("Allow"), Some("POST"));
    assert!(reply.text().contains("POST only"), "{}", reply.text());
}

#[test]
fn delete_and_other_methods_are_answered_405_allowing_post() {
    let game = start();
    let port = game.port();
    for method in ["DELETE", "PUT", "PATCH", "post"] {
        let reply = exchange(port, &Request::new(method, "/mcp", port));
        assert_eq!(reply.status, 405, "{method}");
        assert_eq!(reply.header("Allow"), Some("POST"));
    }
}

#[test]
fn options_is_answered_204_with_no_cors_grant() {
    let game = start();
    let port = game.port();
    let preflight = Request::new("OPTIONS", "/mcp", port)
        .header("Origin", "http://localhost:3000")
        .header("Access-Control-Request-Method", "POST")
        .header("Access-Control-Request-Headers", "content-type");
    let reply = exchange(port, &preflight);
    assert_eq!(reply.status, 204);
    assert!(reply.body.is_empty());
    assert_eq!(reply.header("Content-Length"), None);
    assert!(
        !reply
            .headers
            .iter()
            .any(|(name, _)| name.to_ascii_lowercase().starts_with("access-control-")),
        "a preflight is granted nothing: {:?}",
        reply.headers
    );
}

#[test]
fn head_is_answered_without_a_body_and_the_connection_goes_on() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);
    client.write(&Request::new("HEAD", "/mcp", port).bytes());
    let reply = client.read_reply_head();
    assert_eq!(reply.status, 405);
    // Nothing follows that head: the very next bytes are the next reply.
    assert_eq!(client.send(&Request::post(port, PING)).text(), PONG);
}

#[test]
fn unknown_path_is_answered_404() {
    let game = start();
    let port = game.port();
    for target in [
        "/",
        "/mcp/",
        "/mcp/tools",
        "/sse",
        "/.well-known/oauth-protected-resource",
    ] {
        let reply = exchange(port, &Request::new("GET", target, port));
        assert_eq!(reply.status, 404, "GET {target}");
        assert!(reply.text().contains("/mcp"), "{}", reply.text());
    }
    let posted_elsewhere = exchange(
        port,
        &Request::new("POST", "/elsewhere", port).body(PING.as_bytes()),
    );
    assert_eq!(posted_elsewhere.status, 404);
    assert!(game.tools.calls().is_empty());
}

#[test]
fn endpoint_is_found_with_a_query_string() {
    let game = start();
    let port = game.port();
    let reply = exchange(
        port,
        &Request::new("POST", "/mcp?client=test", port).body(PING.as_bytes()),
    );
    assert_eq!(reply.status, 200);
    assert_eq!(reply.text(), PONG);
}

#[test]
fn request_refused_without_a_body_leaves_the_connection_usable() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);

    let get = client.send(&Request::new("GET", "/mcp", port));
    assert_eq!(get.status, 405);
    assert_eq!(get.header("Connection"), Some("keep-alive"));
    let missing = client.send(&Request::new("GET", "/nowhere", port));
    assert_eq!(missing.status, 404);
    assert_eq!(client.send(&Request::post(port, PING)).text(), PONG);
}

#[test]
fn post_without_content_length_is_answered_411() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);
    let reply = client.send(&Request::post(port, PING).without("Content-Length"));
    assert_eq!(reply.status, 411);
    assert!(reply.text().contains("Content-Length"), "{}", reply.text());
    assert!(client.is_closed(), "the unframed body cannot be skipped");
}

#[test]
fn chunked_body_is_answered_501() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);
    let mut chunked = Request::post(port, "")
        .without("Content-Length")
        .header("Transfer-Encoding", "chunked")
        .bytes();
    chunked.extend_from_slice(format!("{:x}\r\n{PING}\r\n0\r\n\r\n", PING.len()).as_bytes());
    client.write(&chunked);
    let reply = client.read_reply();
    assert_eq!(reply.status, 501);
    assert!(
        reply.text().contains("Transfer-Encoding"),
        "{}",
        reply.text()
    );
    assert!(client.is_closed());
}

#[test]
fn content_length_that_is_not_a_length_is_answered_400() {
    let game = start();
    let port = game.port();
    for length in ["forty", "-1", "+40", "4 0", "0x28"] {
        let reply = exchange(
            port,
            &Request::post(port, PING).header("Content-Length", length),
        );
        assert_eq!(reply.status, 400, "Content-Length: {length}");
        assert!(reply.text().contains("Content-Length"), "{}", reply.text());
    }
}

#[test]
fn oversized_body_is_answered_413_without_being_read() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);
    // Only the head is sent: the answer comes from the declared length alone.
    let head = Request::post(port, "")
        .header("Content-Length", &(BODY_LIMIT + 1).to_string())
        .head_bytes();
    client.write(&head);
    let reply = client.read_reply();
    assert_eq!(reply.status, 413);
    assert!(reply.text().contains("32 MiB"), "{}", reply.text());
    assert_eq!(reply.header("Connection"), Some("close"));
    assert!(client.is_closed());
}

#[test]
fn body_of_exactly_the_limit_is_read_and_served() {
    let game = start();
    let port = game.port();
    // A ping padded with the spaces JSON allows after a value, to the last byte of the limit.
    let mut body = String::with_capacity(BODY_LIMIT);
    body.push_str(PING);
    body.push_str(&" ".repeat(BODY_LIMIT - PING.len()));
    assert_eq!(body.len(), BODY_LIMIT);

    let reply = exchange(port, &Request::post(port, &body));
    assert_eq!(reply.status, 200);
    assert_eq!(reply.text(), PONG);
}

#[test]
fn oversized_headers_are_answered_431() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);
    let request = Request::post(port, PING).header("X-Padding", &"p".repeat(64 * 1024));
    let reply = client.send(&request);
    assert_eq!(reply.status, 431);
    assert!(reply.text().contains("64 KiB"), "{}", reply.text());
    assert!(client.is_closed());
}

#[test]
fn headers_just_under_the_limit_are_served() {
    let game = start();
    let port = game.port();
    let request = Request::post(port, PING).header("X-Padding", &"p".repeat(60 * 1024));
    let reply = exchange(port, &request);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.text(), PONG);
}

#[test]
fn what_is_not_http_is_answered_400() {
    let game = start();
    let port = game.port();
    for garbage in [
        "hello there\r\n\r\n",
        "POST /mcp\r\n\r\n",
        "POST /mcp HTTP/2.0\r\nHost: localhost\r\n\r\n",
        "POST /mcp HTTP/1.1\r\nHost localhost\r\n\r\n",
    ] {
        let mut client = Client::connect(port);
        client.write(garbage.as_bytes());
        let reply = client.read_reply();
        assert_eq!(reply.status, 400, "{garbage:?}");
        assert!(client.is_closed());
    }
}

#[test]
fn body_that_is_not_utf8_is_answered_400() {
    let game = start();
    let port = game.port();
    let reply = exchange(
        port,
        &Request::post(port, "").body(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"\xff\xfe\"}"),
    );
    assert_eq!(reply.status, 400);
    assert!(reply.text().contains("UTF-8"), "{}", reply.text());
}

#[test]
fn body_that_is_not_json_rpc_is_answered_400_with_the_reason() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);

    let not_json = client.send(&Request::post(port, "{\"jsonrpc\":"));
    assert_eq!(not_json.status, 400);
    assert_eq!(
        not_json.header("Content-Type"),
        Some("text/plain; charset=utf-8")
    );
    assert!(not_json.text().contains("not JSON"), "{}", not_json.text());

    let not_rpc = client.send(&Request::post(port, "{\"id\":1,\"method\":\"ping\"}"));
    assert_eq!(not_rpc.status, 400);
    assert!(not_rpc.text().contains("jsonrpc"), "{}", not_rpc.text());

    // Both bodies were read whole, so the connection carried on through them.
    assert_eq!(client.send(&Request::post(port, PING)).text(), PONG);
}

#[test]
fn client_that_waits_for_100_continue_is_told_to_send_its_body() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);
    let request = Request::post(port, PING).header("Expect", "100-continue");

    client.write(&request.head_bytes());
    let interim = client.read_reply();
    assert_eq!(interim.status, 100);

    client.write(PING.as_bytes());
    let reply = client.read_reply();
    assert_eq!(reply.status, 200);
    assert_eq!(reply.text(), PONG);
}

#[test]
fn body_arriving_in_pieces_is_put_together() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);
    let request = Request::post(port, PING).bytes();
    for piece in request.chunks(7) {
        client.write(piece);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(client.read_reply().text(), PONG);
}
