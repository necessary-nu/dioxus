#![doc = include_str!("../README.md")]
#![doc(html_logo_url = "https://avatars.githubusercontent.com/u/79236386")]
#![doc(html_favicon_url = "https://avatars.githubusercontent.com/u/79236386")]

mod adapters;
#[allow(unused_imports)]
pub use adapters::*;

pub mod pool;
use dioxus_interpreter_js::NATIVE_JS;
use futures_util::{SinkExt, StreamExt};
pub use pool::*;
mod config;
mod document;
mod events;
mod history;
pub use config::*;
#[cfg(feature = "axum")]
pub mod launch;

pub trait WebsocketTx: SinkExt<String, Error = LiveViewError> {}
impl<T> WebsocketTx for T where T: SinkExt<String, Error = LiveViewError> {}

pub trait WebsocketRx: StreamExt<Item = Result<String, LiveViewError>> {}
impl<T> WebsocketRx for T where T: StreamExt<Item = Result<String, LiveViewError>> {}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LiveViewError {
    #[error("Sending to client error")]
    SendingFailed,
}

fn handle_edits_code() -> String {
    use dioxus_interpreter_js::unified_bindings::SLEDGEHAMMER_JS;

    let serialize_file_uploads = r#"if (
        target.tagName === "INPUT" &&
        (event.type === "change" || event.type === "input")
      ) {
        const type = target.getAttribute("type");
        if (type === "file") {
          async function read_files() {
            const files = target.files;
            const file_contents = {};

            for (let i = 0; i < files.length; i++) {
              const file = files[i];

              file_contents[file.name] = Array.from(
                new Uint8Array(await file.arrayBuffer())
              );
            }
            let file_engine = {
              files: file_contents,
            };
            contents.files = file_engine;

            if (realId === null) {
              return;
            }
            const message = window.interpreter.sendSerializedEvent({
              name: name,
              element: parseInt(realId),
              data: contents,
              bubbles,
            });
            window.ipc.postMessage(message);
          }
          read_files();
          return;
        }
      }"#;
    let interpreter = format!(
        r#"
    // Bring the sledgehammer code
    {SLEDGEHAMMER_JS}

    // And then extend it with our native bindings
    {NATIVE_JS}
    "#
    )
    .replace("/*POST_EVENT_SERIALIZATION*/", serialize_file_uploads);
    let interpreter = strip_exports(&interpreter);
    let main_js = include_str!("./main.js");
    format!("{interpreter}\n{main_js}")
}

/// The interpreter bundles are ES modules, but the glue runs them as one classic script. Drops each
/// `export` keyword and `export{..};` list, and leaves identifiers that merely contain the word.
fn strip_exports(js: &str) -> String {
    let mut out = String::with_capacity(js.len());
    let mut rest = js;
    while let Some(start) = rest.find("export") {
        let after = &rest[start + "export".len()..];
        let at_boundary = !rest[..start]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$' || c == '.');
        out.push_str(&rest[..start]);
        rest = match after.chars().next() {
            Some('{') if at_boundary => match after.find('}') {
                Some(end) => after[end + 1..]
                    .strip_prefix(';')
                    .unwrap_or(&after[end + 1..]),
                None => after,
            },
            Some(c) if at_boundary && c.is_whitespace() => after.trim_start(),
            _ => {
                out.push_str("export");
                after
            }
        };
    }
    out.push_str(rest);
    out
}

/// Where [`interpreter_glue`] loads the LiveView client from, relative to the websocket endpoint.
/// Serve [`client_js`] there as `text/javascript`.
pub const CLIENT_PATH: &str = "__dioxus/liveview.js";

/// The LiveView client: the interpreter, and the code that connects it to the server and runs the
/// operations the server sends.
pub fn client_js() -> &'static str {
    static CLIENT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CLIENT.get_or_init(handle_edits_code)
}

/// The `<script>` tag that loads the LiveView client and connects this page to the websocket
/// endpoint.
///
/// Once the endpoint is connected, it will send the initial state of the app, and then start
/// processing user events and returning edits to the liveview instance.
///
/// You can pass a relative path prefixed with "/", or enter a full URL including the protocol
/// (`ws:` or `wss:`) as an argument.
///
/// If you enter a relative path, the web client automatically prefixes the host address in
/// `window.location` when creating a web socket to LiveView.
///
/// The client loads from [`CLIENT_PATH`] next to the websocket endpoint, and binding modules from
/// `__dioxus/js/` next to it, so the page needs no inline script and works under a Content
/// Security Policy of `script-src 'self'`. The axum router does this for you; other servers serve
/// [`client_js`] and [`serve_js_module`](crate::serve_js_module)'s modules themselves.
///
/// ```rust
/// use dioxus_liveview::interpreter_glue;
///
/// // Creates websocket connection to same host as current page, and loads /api/__dioxus/liveview.js
/// interpreter_glue("/api/liveview");
///
/// // Creates websocket connection to specified url
/// interpreter_glue("ws://localhost:8080/api/liveview");
/// ```
pub fn interpreter_glue(url_or_path: &str) -> String {
    format!(
        r#"<script defer src="{}" data-ws="{}"></script>"#,
        escape_attribute(&next_to_websocket(url_or_path, CLIENT_PATH)),
        escape_attribute(url_or_path),
    )
}

/// `path` resolved next to the websocket endpoint `ws`, over HTTP for absolute `ws:` URLs.
fn next_to_websocket(ws: &str, path: &str) -> String {
    let (origin, ws_path) = match ws
        .strip_prefix("ws://")
        .map(|rest| ("http://", rest))
        .or_else(|| ws.strip_prefix("wss://").map(|rest| ("https://", rest)))
    {
        Some((scheme, rest)) => {
            let path_start = rest.find('/').unwrap_or(rest.len());
            (
                format!("{scheme}{}", &rest[..path_start]),
                &rest[path_start..],
            )
        }
        None => (String::new(), ws),
    };
    let directory = match ws_path.rfind('/') {
        Some(end) => &ws_path[..=end],
        None => "/",
    };
    format!("{origin}{directory}{path}")
}

fn escape_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_exports_keeps_identifiers() {
        assert_eq!(
            strip_exports("class A{}export{A};export class B{}f(op.export,exports);"),
            "class A{}class B{}f(op.export,exports);"
        );
    }

    #[test]
    fn interpreter_glue_loads_the_client_next_to_the_socket() {
        assert_eq!(
            interpreter_glue("/app/ws"),
            r#"<script defer src="/app/__dioxus/liveview.js" data-ws="/app/ws"></script>"#
        );
        assert_eq!(
            next_to_websocket("wss://example.com:8080/live/ws", CLIENT_PATH),
            "https://example.com:8080/live/__dioxus/liveview.js"
        );
        assert_eq!(
            next_to_websocket("ws://example.com", CLIENT_PATH),
            "http://example.com/__dioxus/liveview.js"
        );
    }

    #[test]
    fn interpreter_glue_quotes_the_url() {
        let glue = interpreter_glue(r#"/ws"></script><script>alert(1)//"#);
        assert!(!glue.contains("<script>"));
        assert!(
            glue.ends_with(r#"data-ws="/ws&quot;>&lt;/script>&lt;script>alert(1)//"></script>"#)
        );
    }
}
