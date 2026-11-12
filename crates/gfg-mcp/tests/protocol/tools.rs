//! The tools: what `tools/list` shows, and what `tools/call` answers for each kind of result a
//! dispatcher can give: text, JSON, an image, a failure, a panic. Part of the `protocol` test
//! binary; `support` supplies the server and its tools.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use xrpg_mcp::{McpServer, ServerInfo, ToolDescriptor, ToolDispatcher, ToolResult};

use crate::support::{call, error, reply_text, result, server, EXPLOSION, PICTURE_BYTES};

/// A `tools/call` request for `params`, whatever they are.
fn call_request(params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params })
}

#[test]
fn tools_list_shows_each_tool_with_its_name_description_and_input_schema() {
    let (server, _) = server();
    let result = result(&server, "tools/list", json!({}));
    let tools = result["tools"].as_array().expect("tools is an array");
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("a tool has a name"))
        .collect();
    assert_eq!(
        names,
        ["echo", "describe", "count", "picture", "fail", "explode"],
        "in the dispatcher's order"
    );
    assert_eq!(
        tools[0],
        json!({
            "name": "echo",
            "description": "Answers with the text it was given.",
            "inputSchema": {
                "type": "object",
                "properties": { "text": { "type": "string" } },
                "required": ["text"],
            },
        })
    );
    assert_eq!(
        result.as_object().expect("an object").len(),
        1,
        "one page holds every tool: no cursor"
    );
}

#[test]
fn tools_list_keeps_each_tools_keys_and_schema_in_the_order_written() {
    let (server, _) = server();
    let text = reply_text(
        &server,
        &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
    );
    assert!(
        text.starts_with(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"tools\":[{\"name\":\"echo\",\
\"description\":\"Answers with the text it was given.\",\
\"inputSchema\":{\"type\":\"object\",\"properties\":{\"text\":{\"type\":\"string\"}},\"required\":[\"text\"]}},"
        ),
        "{text}"
    );
}

#[test]
fn tools_list_asks_the_dispatcher_afresh_each_time() {
    /// A dispatcher whose tool set a test can change.
    struct Growing(Mutex<Vec<ToolDescriptor>>);
    impl ToolDispatcher for Growing {
        fn tools(&self) -> Vec<ToolDescriptor> {
            self.0.lock().expect("no test panics holding it").clone()
        }
        fn call(&self, _name: &str, _arguments: Value) -> ToolResult {
            ToolResult::text("")
        }
    }
    let dispatcher = Arc::new(Growing(Mutex::new(Vec::new())));
    let info = ServerInfo {
        name: "growing".to_string(),
        version: "1".to_string(),
        instructions: String::new(),
    };
    let server = McpServer::new(info, dispatcher.clone());
    assert_eq!(
        result(&server, "tools/list", json!({})),
        json!({ "tools": [] })
    );

    dispatcher
        .0
        .lock()
        .expect("no test panics holding it")
        .push(ToolDescriptor::new(
            "late",
            "Added later.",
            json!({ "type": "object" }),
        ));
    let listed = result(&server, "tools/list", json!({}));
    assert_eq!(listed["tools"][0]["name"], "late");
}

#[test]
fn text_result_is_one_text_block() {
    let (server, _) = server();
    assert_eq!(
        call(&server, "echo", json!({ "text": "hello, \"world\"\n" })),
        json!({
            "content": [{ "type": "text", "text": "hello, \"world\"\n" }],
            "isError": false,
        })
    );
}

#[test]
fn json_result_is_pretty_text_and_the_same_object_as_structured_content() {
    let (server, _) = server();
    let result = call(&server, "describe", json!({ "x": 3, "a": [true] }));
    let structured = json!({ "zebra": 1, "arguments": { "x": 3, "a": [true] } });
    assert_eq!(result["structuredContent"], structured);
    assert_eq!(result["isError"], false);
    assert_eq!(
        result["content"],
        json!([{
            "type": "text",
            "text": "{\n  \"zebra\": 1,\n  \"arguments\": {\n    \"x\": 3,\n    \"a\": [\n      true\n    ]\n  }\n}",
        }]),
        "pretty-printed, keys in the order the tool and the caller wrote them"
    );
}

#[test]
fn json_result_that_is_not_an_object_has_text_but_no_structured_content() {
    let (server, _) = server();
    let result = call(&server, "count", json!({}));
    assert_eq!(
        result,
        json!({
            "content": [{ "type": "text", "text": "[\n  1,\n  2,\n  3\n]" }],
            "isError": false,
        })
    );
}

#[test]
fn structured_content_set_by_hand_is_sent_only_when_it_is_an_object() {
    /// A dispatcher that answers with whatever `structured` value the call's arguments hold.
    struct Structured;
    impl ToolDispatcher for Structured {
        fn tools(&self) -> Vec<ToolDescriptor> {
            Vec::new()
        }
        fn call(&self, _name: &str, arguments: Value) -> ToolResult {
            let mut result = ToolResult::text("done");
            result.structured = Some(arguments["structured"].clone());
            result
        }
    }
    let info = ServerInfo {
        name: "structured".to_string(),
        version: "1".to_string(),
        instructions: String::new(),
    };
    let server = McpServer::new(info, Arc::new(Structured));
    let object = call(&server, "any", json!({ "structured": { "ok": true } }));
    assert_eq!(object["structuredContent"], json!({ "ok": true }));
    for not_an_object in [json!([1]), json!("text"), json!(4), json!(null)] {
        let result = call(&server, "any", json!({ "structured": not_an_object }));
        assert_eq!(
            result,
            json!({ "content": [{ "type": "text", "text": "done" }], "isError": false })
        );
    }
}

#[test]
fn image_result_is_base64_with_its_mime_type_after_the_text() {
    let (server, _) = server();
    // The tool answers with the eight bytes every PNG file starts with, whose base64 is the
    // familiar start of every embedded PNG.
    assert_eq!(PICTURE_BYTES, *b"\x89PNG\r\n\x1a\n");
    assert_eq!(
        call(&server, "picture", json!({})),
        json!({
            "content": [
                { "type": "text", "text": "A picture." },
                { "type": "image", "data": "iVBORw0KGgo=", "mimeType": "image/png" },
            ],
            "isError": false,
        })
    );
}

#[test]
fn failed_tool_is_a_result_with_is_error_not_a_protocol_error() {
    let (server, _) = server();
    assert_eq!(
        call(&server, "fail", json!({})),
        json!({
            "content": [{ "type": "text", "text": "There is no tile at 4, 9." }],
            "isError": true,
        })
    );
}

#[test]
fn unknown_tool_is_the_dispatchers_to_report() {
    let (server, tools) = server();
    let result = call(&server, "no_such_tool", json!({ "a": 1 }));
    assert_eq!(result["isError"], true);
    assert_eq!(
        result["content"][0]["text"],
        "There is no tool named 'no_such_tool'."
    );
    assert_eq!(
        tools.calls(),
        [("no_such_tool".to_string(), json!({ "a": 1 }))]
    );
}

#[test]
fn arguments_reach_the_dispatcher_as_sent() {
    let (server, tools) = server();
    let arguments = json!({ "z": [1, { "deep": null }], "a": "first written, second sent" });
    call(&server, "describe", arguments.clone());
    assert_eq!(tools.calls(), [("describe".to_string(), arguments)]);
}

#[test]
fn missing_or_null_arguments_reach_the_dispatcher_as_an_empty_object() {
    let (server, tools) = server();
    result(&server, "tools/call", json!({ "name": "describe" }));
    result(
        &server,
        "tools/call",
        json!({ "name": "describe", "arguments": null }),
    );
    assert_eq!(
        tools.calls(),
        [
            ("describe".to_string(), json!({})),
            ("describe".to_string(), json!({})),
        ]
    );
}

#[test]
fn call_without_a_string_name_is_invalid_params() {
    let (server, tools) = server();
    for params in [
        json!({}),
        json!({ "arguments": {} }),
        json!({ "name": 7 }),
        json!({ "name": null }),
        json!({ "name": ["echo"] }),
        json!("echo"),
        json!(["echo"]),
    ] {
        let (code, message) = error(&server, &call_request(params.clone()));
        assert_eq!(code, -32602, "params {params}");
        assert!(message.contains("name"), "{message}");
    }
    // And with no params at all.
    let (code, _) = error(
        &server,
        &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call" }),
    );
    assert_eq!(code, -32602);
    assert!(tools.calls().is_empty(), "nothing was run");
}

#[test]
fn call_with_arguments_that_are_not_an_object_is_invalid_params() {
    let (server, tools) = server();
    for arguments in [json!([1, 2]), json!("text"), json!(3), json!(true)] {
        let params = json!({ "name": "echo", "arguments": arguments });
        let (code, message) = error(&server, &call_request(params.clone()));
        assert_eq!(code, -32602, "params {params}");
        assert!(message.contains("arguments"), "{message}");
    }
    assert!(tools.calls().is_empty(), "nothing was run");
}

#[test]
fn panicking_tool_answers_is_error_naming_the_tool_and_what_it_said() {
    let (server, _) = server();
    let result = call(&server, "explode", json!({}));
    assert_eq!(result["isError"], true);
    let text = result["content"][0]["text"].as_str().expect("a text block");
    assert!(text.contains("'explode'"), "names the tool: {text}");
    assert!(text.contains(EXPLOSION), "says what the panic said: {text}");
    assert_eq!(result["content"].as_array().map(Vec::len), Some(1));
    assert_eq!(result.get("structuredContent"), None);
}

#[test]
fn server_goes_on_answering_after_a_tool_panicked() {
    let (server, tools) = server();
    call(&server, "explode", json!({}));
    assert_eq!(
        call(&server, "echo", json!({ "text": "still here" }))["content"][0]["text"],
        "still here"
    );
    let listed = result(&server, "tools/list", json!({}));
    assert_eq!(listed["tools"].as_array().map(Vec::len), Some(6));
    assert_eq!(tools.calls().len(), 2);
}
