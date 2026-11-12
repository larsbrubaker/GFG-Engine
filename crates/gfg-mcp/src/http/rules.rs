//! Which requests the listener serves, decided from a request's head alone, before any of its
//! body is read.
//!
//! The server's tools can change files in a developer's checkout, so who may call them matters.
//! Binding to loopback keeps other machines out; these rules keep out the one remaining stranger,
//! a web page open in the developer's own browser, which can send requests to 127.0.0.1 too:
//!
//! - `Host` must name this machine. A page whose own domain was made to resolve to 127.0.0.1 (DNS
//!   rebinding) reaches the socket, but its requests still carry that domain here.
//! - `Origin`, which a browser adds to a page's cross-site requests and a developer's client
//!   has no reason to send, must be a localhost one when it is there.
//! - With a token configured, the request must carry it.
//!
//! Only then is the request looked at for what it asks: the one endpoint, by POST. `connection`
//! asks [`admit`] for every request and writes the refusal it returns.

use super::request::RequestHead;
use super::response::Response;

/// The one path the server answers on.
pub(super) const ENDPOINT_PATH: &str = "/mcp";

/// The names a request may call this machine by, as a `Host` header or an origin spells them.
const LOCAL_HOSTS: [&str; 3] = ["127.0.0.1", "localhost", "[::1]"];

/// `Ok` for a POST to the endpoint that passed every check: read its body and serve it. `Err` is
/// the reply to send instead. The checks run in an order that tells a stranger nothing: a page
/// is refused for being a page before the token, the path or the method is so much as compared.
pub(super) fn admit(head: &RequestHead, token: Option<&str>) -> Result<(), Response> {
    if !head
        .header("Host")
        .is_some_and(|host| is_local_authority(&host))
    {
        return Err(Response::text(
            403,
            "Refused: the Host header must name this machine (127.0.0.1, localhost or [::1], \
             with or without a port).",
        ));
    }
    if head
        .header("Origin")
        .is_some_and(|origin| !is_local_origin(&origin))
    {
        return Err(Response::text(
            403,
            "Refused: the Origin header, when a request has one, must be a plain-http page on \
             this machine (http://localhost, http://127.0.0.1 or http://[::1], with or without \
             a port).",
        ));
    }
    if let Some(token) = token {
        if !bearer_matches(head.header("Authorization").as_deref(), token) {
            return Err(Response::text(
                401,
                "Refused: this server needs its token, sent as the header \
                 \"Authorization: Bearer <token>\".",
            )
            .with_header("WWW-Authenticate", "Bearer"));
        }
    }
    if head.path() != ENDPOINT_PATH {
        return Err(Response::text(404, "Not found: the MCP endpoint is /mcp."));
    }
    match head.method.as_str() {
        "POST" => Ok(()),
        // What a browser asks before a cross-site POST. The answer grants nothing: with no
        // Access-Control header in it, the browser does not send the POST.
        "OPTIONS" => Err(Response::empty(204).with_header("Allow", "POST")),
        "GET" => Err(Response::text(
            405,
            "The MCP endpoint answers POST only: this server has no event stream to GET.",
        )
        .with_header("Allow", "POST")),
        "DELETE" => Err(Response::text(
            405,
            "The MCP endpoint answers POST only: this server keeps no session to DELETE.",
        )
        .with_header("Allow", "POST")),
        _ => {
            Err(Response::text(405, "The MCP endpoint answers POST only.")
                .with_header("Allow", "POST"))
        }
    }
}

/// Whether `authority` (a `Host` header's value, or an origin's part after the scheme) names this
/// machine: one of [`LOCAL_HOSTS`], alone or followed by `:port`. Anything more (a longer domain
/// that merely starts with `localhost`, a user-info part, a path) is someone else.
pub(super) fn is_local_authority(authority: &str) -> bool {
    let authority = authority.to_ascii_lowercase();
    LOCAL_HOSTS.iter().any(|host| {
        authority
            .strip_prefix(host)
            .is_some_and(|rest| rest.is_empty() || rest.strip_prefix(':').is_some_and(is_port))
    })
}

fn is_port(text: &str) -> bool {
    !text.is_empty()
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && text.parse::<u16>().is_ok()
}

/// Whether `origin` is a page served from this machine over plain HTTP. `null` (a sandboxed page)
/// and every other scheme are not.
pub(super) fn is_local_origin(origin: &str) -> bool {
    let scheme = "http://";
    origin
        .get(..scheme.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
        && is_local_authority(&origin[scheme.len()..])
}

/// Whether an `Authorization` header's value is `Bearer <token>` for this server's token.
pub(super) fn bearer_matches(authorization: Option<&str>, token: &str) -> bool {
    let Some((scheme, credentials)) = authorization.and_then(|value| value.split_once(' ')) else {
        return false;
    };
    scheme.eq_ignore_ascii_case("Bearer")
        && constant_time_eq(credentials.trim_start().as_bytes(), token.as_bytes())
}

/// Equality whose time does not depend on where the two differ, so the time a refusal takes
/// never hints at how much of a guessed token was right. Different lengths are unequal at once:
/// a token's length is not the secret.
pub(super) fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let difference = left
        .iter()
        .zip(right)
        .fold(0u8, |difference, (a, b)| difference | (a ^ b));
    std::hint::black_box(difference) == 0
}
