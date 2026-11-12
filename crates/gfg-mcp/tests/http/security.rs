//! Who is let in: the `Host` and `Origin` checks that keep a web page in the developer's browser
//! from driving the game, and the bearer token. Each refusal is checked for its status and for
//! the sentence that says which rule refused it. Part of the `http` test binary; `support`
//! supplies the listener and the client.

use serde_json::json;

use crate::support::{
    exchange, start, start_with_token, tool_call, Client, Reply, Request, PING, PONG,
};

/// Whether any header of the reply is one of the CORS grants a browser looks for.
fn grants_cors(reply: &Reply) -> bool {
    reply
        .headers
        .iter()
        .any(|(name, _)| name.to_ascii_lowercase().starts_with("access-control-"))
}

#[test]
fn request_naming_another_host_is_refused_403_and_told_why() {
    let game = start();
    let port = game.port();
    for host in [
        "example.com".to_string(),
        format!("example.com:{port}"),
        format!("127.0.0.1.example.com:{port}"),
        format!("localhost.example.com:{port}"),
        format!("192.168.1.20:{port}"),
        format!("0.0.0.0:{port}"),
    ] {
        let reply = exchange(port, &Request::post(port, PING).header("Host", &host));
        assert_eq!(reply.status, 403, "Host: {host}");
        assert_eq!(
            reply.header("Content-Type"),
            Some("text/plain; charset=utf-8")
        );
        assert!(reply.text().contains("Host header"), "{}", reply.text());
    }
}

#[test]
fn request_without_a_host_header_is_refused_403() {
    let game = start();
    let port = game.port();
    let reply = exchange(port, &Request::post(port, PING).without("Host"));
    assert_eq!(reply.status, 403);
    assert!(reply.text().contains("Host header"), "{}", reply.text());
}

#[test]
fn every_name_for_this_machine_is_served() {
    let game = start();
    let port = game.port();
    for host in [
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "[::1]".to_string(),
    ] {
        let reply = exchange(port, &Request::post(port, PING).header("Host", &host));
        assert_eq!(reply.status, 200, "Host: {host}");
        assert_eq!(reply.text(), PONG);
    }
}

#[test]
fn request_from_a_foreign_web_page_is_refused_403_and_told_why() {
    let game = start();
    let port = game.port();
    for origin in [
        "https://example.com",
        "http://example.com",
        "http://localhost.example.com",
        "https://localhost:3000",
        "null",
    ] {
        let reply = exchange(port, &Request::post(port, PING).header("Origin", origin));
        assert_eq!(reply.status, 403, "Origin: {origin}");
        assert!(reply.text().contains("Origin header"), "{}", reply.text());
        assert!(!grants_cors(&reply));
    }
}

#[test]
fn request_from_a_page_on_this_machine_is_served_without_a_cors_grant() {
    let game = start();
    let port = game.port();
    for origin in [
        "http://localhost:3000",
        "http://localhost",
        "http://127.0.0.1:5173",
        "http://[::1]:8080",
    ] {
        let reply = exchange(port, &Request::post(port, PING).header("Origin", origin));
        assert_eq!(reply.status, 200, "Origin: {origin}");
        assert_eq!(reply.text(), PONG);
        assert!(!grants_cors(&reply));
    }
}

#[test]
fn refused_request_never_reaches_a_tool() {
    let game = start_with_token("s3cret");
    let port = game.port();
    let call = Request::post(port, &tool_call(1, "echo", json!({ "text": "let me in" })));

    let wrong_host = exchange(
        port,
        &call
            .clone()
            .header("Authorization", "Bearer s3cret")
            .header("Host", "example.com"),
    );
    assert_eq!(wrong_host.status, 403);
    let foreign_page = exchange(
        port,
        &call
            .clone()
            .header("Authorization", "Bearer s3cret")
            .header("Origin", "https://example.com"),
    );
    assert_eq!(foreign_page.status, 403);
    let no_token = exchange(port, &call);
    assert_eq!(no_token.status, 401);

    assert!(game.tools.calls().is_empty());
}

#[test]
fn refusal_sent_before_a_large_body_was_read_still_reaches_the_client() {
    let game = start();
    let port = game.port();
    let megabyte = "x".repeat(1024 * 1024);
    let request = Request::post(port, &tool_call(1, "echo", json!({ "text": megabyte })))
        .header("Host", "example.com");

    // The whole megabyte is written before the client reads; the server answers on the head.
    let mut client = Client::connect(port);
    let reply = client.send(&request);
    assert_eq!(reply.status, 403);
    assert!(reply.text().contains("Host header"), "{}", reply.text());
    assert_eq!(reply.header("Connection"), Some("close"));
    assert!(client.is_closed());
    assert!(game.tools.calls().is_empty());
}

#[test]
fn token_is_required_when_one_is_configured() {
    let game = start_with_token("s3cret");
    let port = game.port();
    let reply = exchange(port, &Request::post(port, PING));
    assert_eq!(reply.status, 401);
    assert_eq!(reply.header("WWW-Authenticate"), Some("Bearer"));
    let reason = reply.text();
    assert!(reason.contains("Authorization: Bearer"), "{reason}");
    assert!(
        !reason.contains("s3cret"),
        "the refusal does not give the token away"
    );
}

#[test]
fn request_carrying_the_token_is_served() {
    let game = start_with_token("s3cret");
    let port = game.port();
    let reply = exchange(
        port,
        &Request::post(port, PING).header("Authorization", "Bearer s3cret"),
    );
    assert_eq!(reply.status, 200);
    assert_eq!(reply.text(), PONG);

    let call = exchange(
        port,
        &Request::post(port, &tool_call(2, "echo", json!({ "text": "in" })))
            .header("authorization", "bearer s3cret"),
    );
    assert_eq!(call.json()["result"]["content"][0]["text"], "in");
}

#[test]
fn request_carrying_a_wrong_token_is_refused_401() {
    let game = start_with_token("s3cret");
    let port = game.port();
    for authorization in [
        "Bearer wrong",
        "Bearer s3cre",
        "Bearer s3cret1",
        "Bearer S3CRET",
        "Bearer",
        "Basic s3cret",
        "s3cret",
    ] {
        let reply = exchange(
            port,
            &Request::post(port, PING).header("Authorization", authorization),
        );
        assert_eq!(reply.status, 401, "Authorization: {authorization}");
        assert_eq!(reply.header("WWW-Authenticate"), Some("Bearer"));
    }
}

#[test]
fn token_guards_every_path_and_method() {
    let game = start_with_token("s3cret");
    let port = game.port();
    for (method, target) in [
        ("GET", "/mcp"),
        ("GET", "/"),
        ("OPTIONS", "/mcp"),
        ("DELETE", "/mcp"),
    ] {
        let reply = exchange(port, &Request::new(method, target, port));
        assert_eq!(reply.status, 401, "{method} {target}");
    }
}

#[test]
fn foreign_web_page_is_refused_as_a_page_even_when_it_carries_the_token() {
    let game = start_with_token("s3cret");
    let port = game.port();
    let reply = exchange(
        port,
        &Request::post(port, PING)
            .header("Authorization", "Bearer s3cret")
            .header("Origin", "https://example.com"),
    );
    assert_eq!(reply.status, 403);
    assert_eq!(reply.header("WWW-Authenticate"), None);
}

#[test]
fn no_token_is_asked_for_when_none_is_configured() {
    let game = start();
    let port = game.port();
    let reply = exchange(
        port,
        &Request::post(port, PING).header("Authorization", "Bearer anything"),
    );
    assert_eq!(reply.status, 200);
}
