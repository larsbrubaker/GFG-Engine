//! The handshake: what `initialize` tells a client, and which protocol version the two settle
//! on. Part of the `protocol` test binary; `support` supplies the server.

use serde_json::json;
use xrpg_mcp::SUPPORTED_PROTOCOL_VERSIONS;

use crate::support::{reply_text, result, server, INSTRUCTIONS};

#[test]
fn supported_versions_are_the_four_revisions_oldest_first() {
    assert_eq!(
        SUPPORTED_PROTOCOL_VERSIONS,
        ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"]
    );
}

#[test]
fn initialize_answers_a_supported_version_with_the_version_asked_for() {
    let (server, _) = server();
    for version in SUPPORTED_PROTOCOL_VERSIONS {
        let result = result(&server, "initialize", json!({ "protocolVersion": version }));
        assert_eq!(result["protocolVersion"], version);
    }
}

#[test]
fn initialize_answers_an_unknown_version_with_the_newest() {
    let (server, _) = server();
    for version in ["2099-01-01", "2024-10-07", "1", ""] {
        let result = result(&server, "initialize", json!({ "protocolVersion": version }));
        assert_eq!(
            result["protocolVersion"], "2025-11-25",
            "asked for {version:?}"
        );
    }
}

#[test]
fn initialize_without_a_version_answers_the_newest() {
    let (server, _) = server();
    let no_version = result(&server, "initialize", json!({}));
    assert_eq!(no_version["protocolVersion"], "2025-11-25");
    let not_a_string = result(
        &server,
        "initialize",
        json!({ "protocolVersion": 20250618 }),
    );
    assert_eq!(not_a_string["protocolVersion"], "2025-11-25");

    // No params at all: the same.
    let text = reply_text(
        &server,
        &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }),
    );
    assert!(
        text.contains("\"protocolVersion\":\"2025-11-25\""),
        "{text}"
    );
}

#[test]
fn initialize_names_the_server_its_tools_capability_and_its_instructions() {
    let (server, _) = server();
    let result = result(
        &server,
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "a-client", "version": "0.1" },
        }),
    );
    assert_eq!(
        result,
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": "test-game", "version": "1.2.3" },
            "instructions": INSTRUCTIONS,
        })
    );
}

#[test]
fn initialize_reply_is_the_same_bytes_every_time() {
    let (server, _) = server();
    let message = json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "initialize",
        "params": { "protocolVersion": "2025-03-26" },
    });
    let expected = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{{\"protocolVersion\":\"2025-03-26\",\
\"capabilities\":{{\"tools\":{{\"listChanged\":false}}}},\
\"serverInfo\":{{\"name\":\"test-game\",\"version\":\"1.2.3\"}},\
\"instructions\":\"{INSTRUCTIONS}\"}}}}"
    );
    assert_eq!(reply_text(&server, &message), expected);
    assert_eq!(reply_text(&server, &message), expected);
}

#[test]
fn initialize_never_reaches_the_dispatcher() {
    let (server, tools) = server();
    result(
        &server,
        "initialize",
        json!({ "protocolVersion": "2025-06-18" }),
    );
    assert!(tools.calls().is_empty());
}
