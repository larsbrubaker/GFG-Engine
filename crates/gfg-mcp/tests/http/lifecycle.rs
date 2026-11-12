//! The listener's own life: where it binds, what starting can refuse, what stopping does to the
//! port, to idle connections and to a call in flight, and that a panic ends one request and not
//! the listener. Part of the `http` test binary; `support` supplies the listener and the client.

use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr, TcpStream, UdpSocket};
use std::time::Duration;

use serde_json::json;
use xrpg_mcp::{HttpConfig, HttpListener, DEFAULT_PORT};

use crate::support::{
    exchange, rpc, server_over, start, start_serving, tool_call, Client, Fixture, Request,
    TestTools, PING, PONG,
};

/// The address this machine would reach the wider network from, when it has one. Connecting a
/// UDP socket sends nothing; it only makes the system choose the route, and so the address. The
/// destination is one reserved for documentation, which no machine answers at.
fn network_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(("192.0.2.1", 9)).ok()?;
    let address = socket.local_addr().ok()?.ip();
    (!address.is_loopback() && !address.is_unspecified()).then_some(address)
}

#[test]
fn default_port_is_47800_and_the_default_config_uses_it_with_no_token() {
    assert_eq!(DEFAULT_PORT, 47800);
    assert_eq!(
        HttpConfig::default(),
        HttpConfig {
            port: 47800,
            token: None
        }
    );
}

#[test]
fn port_zero_takes_a_free_port_and_the_url_names_it() {
    let game = start();
    let port = game.listener.port();
    assert_ne!(port, 0);
    assert_eq!(game.listener.url(), format!("http://127.0.0.1:{port}/mcp"));
    assert_eq!(exchange(port, &Request::post(port, PING)).text(), PONG);
}

#[test]
fn listener_cannot_be_reached_at_the_machines_network_address() {
    let game = start();
    let port = game.port();
    let Some(address) = network_address() else {
        // A machine with no network has no other address to be reached at.
        eprintln!("no network address on this machine: only loopback exists to listen on");
        return;
    };
    let reached =
        TcpStream::connect_timeout(&SocketAddr::new(address, port), Duration::from_secs(2));
    assert!(
        reached.is_err(),
        "the listener answered at {address}:{port}; it must listen on 127.0.0.1 only"
    );
    assert_eq!(exchange(port, &Request::post(port, PING)).text(), PONG);
}

#[test]
fn port_already_in_use_fails_to_start() {
    let game = start();
    let config = HttpConfig {
        port: game.port(),
        token: None,
    };
    let second = HttpListener::start(server_over(game.tools.clone()), config);
    let error = second.expect_err("the port is taken");
    assert_eq!(error.kind(), ErrorKind::AddrInUse);
    // The first listener is none the worse for it.
    let port = game.port();
    assert_eq!(exchange(port, &Request::post(port, PING)).text(), PONG);
}

#[test]
fn token_no_request_could_carry_fails_to_start() {
    for token in ["", "two words", "line\nbreak", "tab\there", "caf\u{00e9}"] {
        let config = HttpConfig {
            port: 0,
            token: Some(token.to_string()),
        };
        let started = HttpListener::start(server_over(Default::default()), config);
        let error = started.expect_err("the token is refused");
        assert_eq!(error.kind(), ErrorKind::InvalidInput, "token {token:?}");
    }
}

#[test]
fn config_debug_output_does_not_show_the_token() {
    let config = HttpConfig {
        port: 1234,
        token: Some("s3cret".to_string()),
    };
    let shown = format!("{config:?}");
    assert!(shown.contains("1234"), "{shown}");
    assert!(!shown.contains("s3cret"), "{shown}");
}

#[test]
fn stop_releases_the_port_and_a_new_connection_is_refused() {
    let Fixture { listener, tools } = start();
    let port = listener.port();
    assert_eq!(exchange(port, &Request::post(port, PING)).text(), PONG);

    listener.stop();

    let refused = TcpStream::connect(("127.0.0.1", port));
    let error = refused.expect_err("nothing listens after stop");
    assert_eq!(error.kind(), ErrorKind::ConnectionRefused);

    // The port is free for the next listener at once.
    let config = HttpConfig { port, token: None };
    let again =
        HttpListener::start(server_over(tools), config).expect("the port can be bound again");
    assert_eq!(again.port(), port);
    assert_eq!(exchange(port, &Request::post(port, PING)).text(), PONG);
}

#[test]
fn dropping_the_listener_stops_it() {
    let Fixture { listener, .. } = start();
    let port = listener.port();
    drop(listener);
    let error = TcpStream::connect(("127.0.0.1", port)).expect_err("nothing listens after drop");
    assert_eq!(error.kind(), ErrorKind::ConnectionRefused);
}

#[test]
fn request_on_a_connection_kept_from_before_the_stop_is_not_served() {
    let Fixture { listener, tools } = start();
    let port = listener.port();
    let mut client = Client::connect(port);
    assert_eq!(client.send(&Request::post(port, PING)).text(), PONG);

    listener.stop();

    // The connection is either closed already or answers that the server has stopped; what it
    // never does is run the call.
    let call = Request::post(port, &tool_call(2, "echo", json!({ "text": "too late" })));
    if let Some(reply) = client.try_send(&call) {
        assert_eq!(reply.status, 503);
        assert!(reply.text().contains("stopped"), "{}", reply.text());
    }
    assert!(tools.calls().is_empty());
}

#[test]
fn call_already_running_when_the_listener_stops_still_delivers_its_answer() {
    let Fixture { listener, tools } = start();
    let port = listener.port();
    let mut client = Client::connect(port);
    client.write(&Request::post(port, &tool_call(1, "wait", json!({}))).bytes());
    tools.until_a_call_waits();

    // Stopping returns while the call is still inside its tool: it does not wait for it.
    listener.stop();
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());

    tools.release_waiting_calls();
    let reply = client.read_reply();
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["result"]["content"][0]["text"], "waited");
    assert_eq!(reply.header("Connection"), Some("close"));
    assert!(client.is_closed());
}

#[test]
fn panic_outside_a_tool_call_fails_that_request_and_the_listener_goes_on() {
    let game = start_serving(TestTools::with_a_broken_list(), None);
    let port = game.port();
    let mut client = Client::connect(port);

    let reply = client.send(&Request::post(port, &rpc(1, "tools/list", json!({}))));
    assert_eq!(reply.status, 500);
    assert!(reply.text().contains("panicked"), "{}", reply.text());
    assert_eq!(reply.header("Connection"), Some("close"));
    assert!(client.is_closed());

    // Another connection is served as if nothing had happened, and so is the tool the broken
    // list never got to name.
    assert_eq!(exchange(port, &Request::post(port, PING)).text(), PONG);
    let call = exchange(
        port,
        &Request::post(port, &tool_call(2, "echo", json!({ "text": "alive" }))),
    );
    assert_eq!(call.json()["result"]["content"][0]["text"], "alive");
}

#[test]
fn many_clients_at_once_are_each_answered_their_own_reply() {
    let game = start();
    let port = game.port();
    let clients: Vec<_> = (0..16u64)
        .map(|client| {
            std::thread::spawn(move || {
                let mut connection = Client::connect(port);
                for request in 0..8u64 {
                    let text = format!("client {client} request {request}");
                    let reply = connection.send(&Request::post(
                        port,
                        &tool_call(client * 100 + request, "echo", json!({ "text": text })),
                    ));
                    let body = reply.json();
                    assert_eq!(body["id"], client * 100 + request);
                    assert_eq!(body["result"]["content"][0]["text"], text);
                }
            })
        })
        .collect();
    for client in clients {
        client.join().expect("each client got its own answers");
    }
    assert_eq!(game.tools.calls().len(), 16 * 8);
}
