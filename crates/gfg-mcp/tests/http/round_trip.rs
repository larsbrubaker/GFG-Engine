//! What a well-behaved MCP client sees: the handshake, the tool list and a tool call over real
//! connections, kept alive or not, one at a time or several at once. Part of the `http` test
//! binary; `support` supplies the listener and the client.

use serde_json::json;

use crate::support::{exchange, rpc, start, tool_call, Client, Request, PING, PONG};

#[test]
fn client_initializes_lists_the_tools_and_calls_one() {
    let game = start();
    let port = game.port();

    let initialize = exchange(
        port,
        &Request::post(
            port,
            &rpc(
                1,
                "initialize",
                json!({
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "clientInfo": { "name": "a-client", "version": "0.1" },
                }),
            ),
        ),
    );
    assert_eq!(initialize.status, 200);
    assert_eq!(initialize.header("Content-Type"), Some("application/json"));
    assert_eq!(
        initialize.json(),
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "protocolVersion": "2025-06-18",
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "test-game", "version": "1.2.3" },
                "instructions": "Call echo.",
            },
        })
    );

    let initialized = exchange(
        port,
        &Request::post(
            port,
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}",
        ),
    );
    assert_eq!(initialized.status, 202);
    assert!(initialized.body.is_empty(), "a notification has no reply");

    let list = exchange(port, &Request::post(port, &rpc(2, "tools/list", json!({}))));
    assert_eq!(list.status, 200);
    let list = list.json();
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .expect("tools is an array")
        .iter()
        .map(|tool| tool["name"].as_str().expect("a tool has a name"))
        .collect();
    assert_eq!(names, ["echo", "wait", "explode"]);
    assert_eq!(list["result"]["tools"][0]["inputSchema"]["type"], "object");

    let call = exchange(
        port,
        &Request::post(port, &tool_call(3, "echo", json!({ "text": "hello" }))),
    );
    assert_eq!(call.status, 200);
    assert_eq!(
        call.json(),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "result": {
                "content": [{ "type": "text", "text": "hello" }],
                "isError": false,
            },
        })
    );
    assert_eq!(
        game.tools.calls(),
        [("echo".to_string(), json!({ "text": "hello" }))]
    );
}

#[test]
fn two_requests_on_one_connection_are_each_answered() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);

    let first = client.send(&Request::post(port, PING));
    assert_eq!(first.status, 200);
    assert_eq!(first.text(), PONG);
    assert_eq!(first.header("Connection"), Some("keep-alive"));

    let second = client.send(&Request::post(
        port,
        &tool_call(2, "echo", json!({ "text": "again" })),
    ));
    assert_eq!(second.status, 200);
    assert_eq!(second.json()["result"]["content"][0]["text"], "again");
    assert_eq!(second.header("Connection"), Some("keep-alive"));
}

#[test]
fn whole_session_fits_on_one_kept_alive_connection() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);

    let initialize = client.send(&Request::post(
        port,
        &rpc(1, "initialize", json!({ "protocolVersion": "2025-11-25" })),
    ));
    assert_eq!(initialize.json()["result"]["protocolVersion"], "2025-11-25");
    let initialized = client.send(&Request::post(
        port,
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}",
    ));
    assert_eq!(initialized.status, 202);
    assert_eq!(initialized.header("Connection"), Some("keep-alive"));
    let list = client.send(&Request::post(port, &rpc(2, "tools/list", json!({}))));
    assert_eq!(
        list.json()["result"]["tools"].as_array().map(Vec::len),
        Some(3)
    );
    for id in 3..20 {
        let text = format!("call {id}");
        let call = client.send(&Request::post(
            port,
            &tool_call(id, "echo", json!({ "text": text })),
        ));
        assert_eq!(call.json()["id"], id);
        assert_eq!(call.json()["result"]["content"][0]["text"], text);
    }
    assert_eq!(game.tools.calls().len(), 17);
}

#[test]
fn requests_written_together_are_answered_in_order() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);

    let mut both = Request::post(port, &tool_call(1, "echo", json!({ "text": "one" }))).bytes();
    both.extend(Request::post(port, &tool_call(2, "echo", json!({ "text": "two" }))).bytes());
    client.write(&both);

    let first = client.read_reply().json();
    assert_eq!(first["id"], 1);
    assert_eq!(first["result"]["content"][0]["text"], "one");
    let second = client.read_reply().json();
    assert_eq!(second["id"], 2);
    assert_eq!(second["result"]["content"][0]["text"], "two");
}

#[test]
fn connection_close_ends_the_connection_after_the_reply() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);

    let reply = client.send(&Request::post(port, PING).header("Connection", "close"));
    assert_eq!(reply.status, 200);
    assert_eq!(reply.text(), PONG);
    assert_eq!(reply.header("Connection"), Some("close"));
    assert!(client.is_closed());
}

#[test]
fn http_1_0_client_is_answered_and_the_connection_closed() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);

    let reply = client.send(&Request::post(port, PING).version("HTTP/1.0"));
    assert_eq!(reply.status, 200);
    assert_eq!(reply.text(), PONG);
    assert_eq!(reply.header("Connection"), Some("close"));
    assert!(client.is_closed());
}

#[test]
fn reply_with_non_ascii_text_is_framed_by_its_length_in_bytes() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);
    let text = "peste noire: \u{2620} \u{00e9}t\u{00e9}";

    let reply = client.send(&Request::post(
        port,
        &tool_call(1, "echo", json!({ "text": text })),
    ));
    assert_eq!(reply.json()["result"]["content"][0]["text"], text);
    assert_eq!(
        reply.header("Content-Length"),
        Some(reply.body.len().to_string().as_str())
    );
    // Had the length been counted in characters, the rest of that reply would be read here as
    // the start of this one.
    assert_eq!(client.send(&Request::post(port, PING)).text(), PONG);
}

#[test]
fn megabyte_travels_whole_in_both_directions() {
    let game = start();
    let port = game.port();
    let text = "0123456789abcdef".repeat(64 * 1024);

    let reply = exchange(
        port,
        &Request::post(port, &tool_call(1, "echo", json!({ "text": text }))),
    );
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["result"]["content"][0]["text"], text.as_str());
}

#[test]
fn call_that_blocks_on_one_connection_does_not_hold_up_another() {
    let game = start();
    let port = game.port();

    let mut slow = Client::connect(port);
    slow.write(&Request::post(port, &tool_call(1, "wait", json!({}))).bytes());
    game.tools.until_a_call_waits();

    // The first call is still inside its tool; a second client is served all the same.
    let quick = exchange(
        port,
        &Request::post(port, &tool_call(2, "echo", json!({ "text": "meanwhile" }))),
    );
    assert_eq!(quick.json()["result"]["content"][0]["text"], "meanwhile");

    game.tools.release_waiting_calls();
    let waited = slow.read_reply();
    assert_eq!(waited.json()["result"]["content"][0]["text"], "waited");
}

#[test]
fn panicking_tool_is_answered_as_a_failed_call_and_the_connection_goes_on() {
    let game = start();
    let port = game.port();
    let mut client = Client::connect(port);

    let reply = client.send(&Request::post(port, &tool_call(1, "explode", json!({}))));
    assert_eq!(reply.status, 200);
    let body = reply.json();
    let result = &body["result"];
    assert_eq!(result["isError"], true);
    let text = result["content"][0]["text"].as_str().expect("a text block");
    assert!(text.contains("'explode'"), "{text}");

    assert_eq!(client.send(&Request::post(port, PING)).text(), PONG);
}
