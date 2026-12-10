# dioxus-js

Typed bindings to JavaScript that is fixed at build time.

`#[dioxus::js]` binds a JavaScript function to an async Rust function. The Rust signature is the
source of truth for types: arguments go in as their JSON form, and the result comes back as the
binding's `Result<T, JsCallError>`.

```rust, ignore
use dioxus::prelude::*;

// Inline: the string is a JavaScript function expression.
#[dioxus::js("(id) => document.getElementById(id)?.getBoundingClientRect().width ?? 0")]
async fn element_width(id: &str) -> Result<f64, JsCallError>;

// Module: each function calls the export of the same name. The path is relative to the crate root.
#[dioxus::js(module = "/assets/chart.js")]
extern "C" {
    async fn render_chart(target: &MountedData, data: &[f64]) -> Result<(), JsCallError>;
    #[js(name = "watchZoom")]
    async fn watch_zoom(target: &MountedData, events: JsSender<f64>) -> Result<JsHandle, JsCallError>;
}
```

Arguments:

- numbers, booleans and strings pass directly;
- `&MountedData` arrives as the DOM element;
- [`JsSender<T>`] arrives as `{ send(value) }`, with values read from its [`JsStream`];
- [`JsReceiver<T>`] arrives as `{ recv() }`, fed by its [`JsSink`];
- anything else that implements `Serialize` arrives as its JSON form.

Results deserialize into `T`. A binding that returns [`JsHandle`] must return a function, which runs
when the handle is dropped. The error type can be anything that converts from [`JsCallError`], so
`dioxus::Result<T>` works too.

## How calls travel

On web the macro lowers to a wasm-bindgen import, and wasm-bindgen ships the JavaScript as a static
snippet file. Desktop, mobile and LiveView run Rust outside the page: there each call is a `call`
operation over the page's [`bridge::JsBridge`], and the page imports the binding's module from the
renderer at [`bridge::MODULE_PATH`]. Native (Blitz) and server rendering have no page, so calls
return [`JsCallError::Unsupported`].

None of these paths evaluates JavaScript source at runtime, so apps work under
`script-src 'self' 'wasm-unsafe-eval'`.

## Migrating from `document::eval`

`document::eval` is gone: it built JavaScript source at runtime, which needed `unsafe-eval` and
invited injection. Each kind of use has a replacement.

| You used eval to | Use instead |
| --- | --- |
| call an element method: `showModal`, `close`, `click`, `focus`, measure or scroll | `MountedData`: `show_modal`, `close`, `click`, `set_focus`, `get_client_rect`, `scroll_to`, ... |
| read the viewport size, visual viewport or device pixel ratio | `MountedData::window_metrics` |
| listen on `window` or `document` | `document::Window { onkeydown: .. }` and `document::Document { .. }` |
| `setTimeout`, `setInterval`, or sleep | `dioxus::timers`: `use_timeout`, `use_interval`, `use_debounce`, `sleep` |
| set the title or add head elements | `document::Title`, `Meta`, `Link`, `Stylesheet`, `Script { src }` |
| call into a JavaScript library or the browser | an inline or module `#[dioxus::js]` binding |
| stream values with `dioxus.send` / `dioxus.recv` | `JsSender` / `JsReceiver` arguments |
| run cleanup when a component unmounts | return a function and keep the `JsHandle` in a hook |

Values that used to be formatted into the script become binding arguments, so they arrive as data:

```rust, ignore
// Before: the id becomes code if it contains a quote.
document::eval(&format!("document.getElementById('{id}').showModal()"));

// After, with an element:
dialog.show_modal().await?;

// After, with a binding:
#[dioxus::js("(id) => document.getElementById(id)?.showModal()")]
async fn show_modal(id: &str) -> Result<(), JsCallError>;
```

JavaScript known only at runtime, such as a user's script in a playground, has no replacement by
design. An app that needs it can write its own binding that calls `new Function`, and allow
`unsafe-eval` in its own Content Security Policy.
