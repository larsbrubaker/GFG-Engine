//! The JSON-RPC rules around the methods: which messages get a reply, which get none, which are
//! refused, and how a batch is answered. Part of the `protocol` test binary; `support` supplies
//! the server.

use serde_json::{json, Value};
use xrpg_mcp::{McpServer, Outcome};

use crate::support::{error, reply, reply_text, server};

/// What `body`, sent as it is, comes to.
fn outcome(server: &McpServer, body: &str) -> Outcome {
    server.handle_body(body)
}

/// The reason a body was refused with, which it must have been.
fn bad_request(server: &McpServer, body: &str) -> String {
    match outcome(server, body) {
        Outcome::BadRequest(reason) => reason,
        other => panic!("{body} should be a bad request, got {other:?}"),
    }
}

/// The replies a batch got, which must have been answered with an array.
fn batch_replies(server: &McpServer, batch: &Value) -> Vec<Value> {
    match reply(server, batch) {
        Value::Array(replies) => replies,
        other => panic!("a batch is answered with an array, got {other}"),
    }
}

#[test]
fn server_can_be_shared_between_threads() {
    fn assert_send_and_sync<T: Send + Sync>() {}
    assert_send_and_sync::<McpServer>();
}

#[test]
fn ping_answers_an_empty_result() {
    let (server, _) = server();
    assert_eq!(
        reply_text(
            &server,
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" })
        ),
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}"
    );
}

#[test]
fn reply_carries_the_requests_id_as_it_was_sent() {
    let (server, _) = server();
    for id in [
        json!(0),
        json!(-4),
        json!(18446744073709551615u64),
        json!("abc"),
        json!(""),
    ] {
        let reply = reply(
            &server,
            &json!({ "jsonrpc": "2.0", "id": id, "method": "ping" }),
        );
        assert_eq!(reply["id"], id);
        assert_eq!(reply["jsonrpc"], "2.0");
    }
}

#[test]
fn unknown_method_is_method_not_found_naming_the_method() {
    let (server, _) = server();
    for method in ["resources/list", "prompts/list", "tools/run", "Ping", ""] {
        let (code, message) = error(
            &server,
            &json!({ "jsonrpc": "2.0", "id": 3, "method": method }),
        );
        assert_eq!(code, -32601, "method {method:?}");
        assert!(message.contains(method), "{message}");
    }
}

#[test]
fn error_reply_carries_the_requests_id() {
    let (server, _) = server();
    let reply = reply(
        &server,
        &json!({ "jsonrpc": "2.0", "id": "req-9", "method": "nope" }),
    );
    assert_eq!(reply["id"], "req-9");
    assert_eq!(reply["jsonrpc"], "2.0");
}

#[test]
fn notification_is_accepted_without_a_reply() {
    let (server, _) = server();
    for notification in [
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 4 } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/never-heard-of-it" }),
    ] {
        assert_eq!(
            outcome(&server, &notification.to_string()),
            Outcome::Accepted,
            "{notification}"
        );
    }
}

#[test]
fn tool_call_sent_as_a_notification_is_accepted_and_never_run() {
    let (server, tools) = server();
    let notification = json!({
        "jsonrpc": "2.0",
        "method": "tools/call",
        "params": { "name": "echo", "arguments": { "text": "hi" } },
    });
    assert_eq!(
        outcome(&server, &notification.to_string()),
        Outcome::Accepted
    );
    assert!(tools.calls().is_empty());
}

#[test]
fn response_from_the_client_is_accepted_without_a_reply() {
    let (server, _) = server();
    for response in [
        json!({ "jsonrpc": "2.0", "id": 5, "result": {} }),
        json!({ "jsonrpc": "2.0", "id": "a", "error": { "code": -32601, "message": "no" } }),
        json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "what?" } }),
    ] {
        assert_eq!(
            outcome(&server, &response.to_string()),
            Outcome::Accepted,
            "{response}"
        );
    }
}

#[test]
fn body_that_is_not_json_is_a_bad_request_saying_so() {
    let (server, _) = server();
    for body in [
        "",
        "   ",
        "{",
        "{\"jsonrpc\":\"2.0\",",
        "ping",
        "{'id':1}",
        "{} {}",
    ] {
        let reason = bad_request(&server, body);
        assert!(reason.contains("not JSON"), "{body:?} gave {reason:?}");
    }
}

#[test]
fn json_that_is_not_a_json_rpc_2_message_is_a_bad_request() {
    let (server, tools) = server();
    for message in [
        json!(7),
        json!("ping"),
        json!(null),
        json!(true),
        json!({}),
        json!({ "id": 1, "method": "ping" }),
        json!({ "jsonrpc": "1.0", "id": 1, "method": "ping" }),
        json!({ "jsonrpc": 2.0, "id": 1, "method": "ping" }),
        json!({ "jsonrpc": "2.0", "id": 1 }),
        json!({ "jsonrpc": "2.0", "result": {} }),
        json!({ "jsonrpc": "2.0", "id": 1, "method": 5 }),
        json!({ "jsonrpc": "2.0", "id": null, "method": "ping" }),
        json!({ "jsonrpc": "2.0", "id": true, "method": "ping" }),
        json!({ "jsonrpc": "2.0", "id": [1], "method": "ping" }),
        json!({ "jsonrpc": "2.0", "id": { "n": 1 }, "method": "tools/call", "params": { "name": "echo" } }),
    ] {
        let reason = bad_request(&server, &message.to_string());
        assert!(!reason.is_empty(), "{message} is refused with a reason");
    }
    assert!(tools.calls().is_empty(), "nothing was run");
}

#[test]
fn batch_is_answered_with_its_replies_in_order() {
    let (server, tools) = server();
    let replies = batch_replies(
        &server,
        &json!([
            { "jsonrpc": "2.0", "id": "first", "method": "ping" },
            { "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "echo", "arguments": { "text": "two" } } },
            { "jsonrpc": "2.0", "id": 3, "method": "no/such" },
            { "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "echo", "arguments": { "text": "four" } } },
        ]),
    );
    assert_eq!(replies.len(), 4);
    assert_eq!(
        replies[0],
        json!({ "jsonrpc": "2.0", "id": "first", "result": {} })
    );
    assert_eq!(replies[1]["id"], 2);
    assert_eq!(replies[1]["result"]["content"][0]["text"], "two");
    assert_eq!(replies[2]["id"], 3);
    assert_eq!(replies[2]["error"]["code"], -32601);
    assert_eq!(replies[3]["id"], 4);
    assert_eq!(replies[3]["result"]["content"][0]["text"], "four");
    let called: Vec<Value> = tools
        .calls()
        .into_iter()
        .map(|(_, arguments)| arguments)
        .collect();
    assert_eq!(
        called,
        [json!({ "text": "two" }), json!({ "text": "four" })],
        "calls run in the batch's order"
    );
}

#[test]
fn batch_answers_only_its_requests() {
    let (server, _) = server();
    let replies = batch_replies(
        &server,
        &json!([
            { "jsonrpc": "2.0", "method": "notifications/initialized" },
            { "jsonrpc": "2.0", "id": 1, "method": "ping" },
            { "jsonrpc": "2.0", "id": 9, "result": {} },
        ]),
    );
    assert_eq!(
        replies,
        [json!({ "jsonrpc": "2.0", "id": 1, "result": {} })]
    );
}

#[test]
fn batch_of_one_request_is_still_answered_with_an_array() {
    let (server, _) = server();
    assert_eq!(
        reply_text(
            &server,
            &json!([{ "jsonrpc": "2.0", "id": 1, "method": "ping" }])
        ),
        "[{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}]"
    );
}

#[test]
fn batch_of_notifications_and_responses_is_accepted_without_a_reply() {
    let (server, _) = server();
    let batch = json!([
        { "jsonrpc": "2.0", "method": "notifications/initialized" },
        { "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 1 } },
        { "jsonrpc": "2.0", "id": 9, "result": {} },
    ]);
    assert_eq!(outcome(&server, &batch.to_string()), Outcome::Accepted);
}

#[test]
fn empty_batch_is_a_bad_request() {
    let (server, _) = server();
    let reason = bad_request(&server, "[]");
    assert!(reason.contains("empty batch"), "{reason}");
}

#[test]
fn batch_member_that_is_not_json_rpc_gets_an_invalid_request_error_in_its_place() {
    let (server, _) = server();
    let replies = batch_replies(
        &server,
        &json!([
            7,
            { "jsonrpc": "2.0", "id": 1, "method": "ping" },
            { "jsonrpc": "1.0", "id": "old", "method": "ping" },
            { "jsonrpc": "2.0", "id": null, "method": "ping" },
        ]),
    );
    assert_eq!(replies.len(), 4);
    assert_eq!(replies[0]["id"], Value::Null);
    assert_eq!(replies[0]["error"]["code"], -32600);
    assert_eq!(
        replies[1],
        json!({ "jsonrpc": "2.0", "id": 1, "result": {} })
    );
    assert_eq!(
        replies[2]["id"], "old",
        "the refusal names the message it refuses"
    );
    assert_eq!(replies[2]["error"]["code"], -32600);
    assert_eq!(replies[3]["id"], Value::Null);
    assert_eq!(replies[3]["error"]["code"], -32600);
    for refused in [&replies[0], &replies[2], &replies[3]] {
        assert_eq!(refused.get("result"), None);
        assert!(refused["error"]["message"]
            .as_str()
            .is_some_and(|text| !text.is_empty()));
    }
}

#[test]
fn batch_holding_only_what_is_not_json_rpc_is_answered_with_an_error_for_each() {
    let (server, _) = server();
    let replies = batch_replies(&server, &json!([1, "two", null]));
    assert_eq!(replies.len(), 3);
    assert!(replies
        .iter()
        .all(|reply| reply["error"]["code"] == -32600 && reply["id"].is_null()));
}
