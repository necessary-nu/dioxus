//! Calling JavaScript from Rust with `#[dioxus::js]`.
//!
//! A binding's JavaScript is fixed when the app is built: an inline function expression, or an
//! export of a JavaScript module in the crate. Its Rust signature carries the types, so arguments
//! and results are checked at compile time and nothing is evaluated from a string at runtime.
//!
//! Bindings work wherever the app renders into a webview or browser: web, desktop, mobile and
//! LiveView. Native renderers have no JavaScript, and bindings return `JsCallError::Unsupported` there.

use dioxus::prelude::*;

fn main() {
    dioxus::launch(app);
}

// An inline binding: the string is a JavaScript function expression called with the arguments.
#[dioxus::js("(a, b) => Math.hypot(a, b)")]
async fn hypotenuse(a: f64, b: f64) -> Result<f64, JsCallError>;

// Module bindings call the exports of a file. The path is relative to the crate root.
#[dioxus::js(module = "/examples/08-apis/js_bindings.js")]
extern "C" {
    /// Report the element's width as it changes. The observer runs until the handle is dropped.
    #[js(name = "watchWidth")]
    async fn watch_width(
        element: &MountedData,
        widths: JsSender<f64>,
    ) -> Result<JsHandle, JsCallError>;

    /// Log each message Rust sends, until the sink is dropped.
    #[js(name = "logMessages")]
    async fn log_messages(messages: JsReceiver<String>) -> Result<(), JsCallError>;
}

fn app() -> Element {
    let hypotenuse = use_resource(|| hypotenuse(3.0, 4.0));
    let mut width = use_signal(|| 0.0);
    let mut observer = use_signal(|| None::<JsHandle>);
    let mut log = use_signal(|| None::<JsSink<String>>);

    rsx! {
        p {
            match &*hypotenuse.read() {
                Some(Ok(length)) => rsx! { "A 3 by 4 right triangle has a hypotenuse of {length}." },
                Some(Err(err)) => rsx! { "The binding failed: {err}" },
                None => rsx! { "Measuring..." },
            }
        }

        textarea {
            style: "resize: horizontal; width: 200px;",
            onmounted: move |event| async move {
                let (widths, mut stream) = JsSender::new();
                // Keep the handle: dropping it disconnects the observer.
                if let Ok(handle) = watch_width(&event, widths).await {
                    observer.set(Some(handle));
                }
                while let Some(new_width) = stream.next().await {
                    width.set(new_width);
                }
            },
            "Drag my corner"
        }
        p { "The text area is {width}px wide." }

        button {
            onclick: move |_| {
                if log.peek().is_none() {
                    let (messages, sink) = JsReceiver::new();
                    spawn(async move { _ = log_messages(messages).await });
                    log.set(Some(sink));
                }
                if let Some(sink) = &*log.read() {
                    _ = sink.send(format!("The text area is {}px wide", width()));
                }
            },
            "Log the width to the browser console"
        }
    }
}
