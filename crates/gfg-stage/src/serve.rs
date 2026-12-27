//! The server: calls come in on the network's threads and are done one at a time on the caller's
//! own, where the game is.

use std::error::Error;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use gfg_mcp::{
    HttpConfig, HttpListener, McpServer, ServerInfo, ToolDescriptor, ToolDispatcher, ToolResult,
};
use serde_json::Value;

use crate::Said;

/// What a client is told is here.
pub struct Show {
    pub name: String,
    pub version: String,
    /// How to use the tools together.
    pub instructions: String,
    pub tools: Vec<ToolDescriptor>,
}

struct Call {
    name: String,
    arguments: Value,
    answer: Sender<ToolResult>,
}

/// Hands calls to the game's thread and waits for what it says.
struct Desk {
    tools: Vec<ToolDescriptor>,
    calls: Mutex<Sender<Call>>,
}

impl ToolDispatcher for Desk {
    fn tools(&self) -> Vec<ToolDescriptor> {
        self.tools.clone()
    }

    fn call(&self, name: &str, arguments: Value) -> ToolResult {
        let (answer, heard) = channel();
        let call = Call {
            name: name.to_string(),
            arguments,
            answer,
        };
        let sent = self.calls.lock().is_ok_and(|desk| desk.send(call).is_ok());
        if !sent {
            return ToolResult::error("the game has stopped");
        }
        heard
            .recv()
            .unwrap_or_else(|_| ToolResult::error("the game stopped while answering"))
    }
}

fn desk(tools: Vec<ToolDescriptor>) -> (Desk, Receiver<Call>) {
    let (send, calls) = channel();
    let calls_in = Mutex::new(send);
    (
        Desk {
            tools,
            calls: calls_in,
        },
        calls,
    )
}

fn work(calls: Receiver<Call>, mut play: impl FnMut(&str, &Value) -> Said<ToolResult>) {
    for call in calls {
        let said = play(&call.name, &call.arguments);
        // A client that hung up is not the game's trouble.
        let _ = call.answer.send(said.unwrap_or_else(ToolResult::error));
    }
}

/// Serves `show` on 127.0.0.1 at `port`, prints the address, and does every call with `play` on
/// this thread, for as long as the program runs.
pub fn serve(
    show: Show,
    port: u16,
    play: impl FnMut(&str, &Value) -> Said<ToolResult>,
) -> Result<(), Box<dyn Error>> {
    let info = ServerInfo {
        name: show.name,
        version: show.version,
        instructions: show.instructions,
    };
    let (desk, calls) = desk(show.tools);
    let server = Arc::new(McpServer::new(info, Arc::new(desk)));
    let listener = HttpListener::start(server, HttpConfig { port, token: None })?;
    println!("{}", listener.url());
    work(calls, play);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn calls_from_other_threads_are_done_here_one_at_a_time() {
        let (desk, calls) = desk(Vec::new());
        let client = std::thread::spawn(move || {
            let good = desk.call("add", json!({"n": 2}));
            let bad = desk.call("nothing", json!({}));
            // The desk goes, and with it the game's work.
            (good.is_error, bad.is_error)
        });
        let mut sum = 0;
        work(calls, |name, v| match name {
            "add" => {
                sum += v["n"].as_i64().unwrap_or(0);
                Ok(ToolResult::text("added"))
            }
            _ => Err(format!("no tool {name:?}")),
        });
        assert_eq!(client.join().ok(), Some((false, true)));
        assert_eq!(sum, 2);
    }
}
