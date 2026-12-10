//! Adding a script to the document head.
//!
//! `document::Script` injects a `<script>` tag into the page that loads its `src`. Scripts are
//! deduplicated by their `src`, so mounting the same script from multiple components is safe.
//! Inline contents are only for data blocks such as JSON-LD: code you run from Rust goes through
//! a `#[dioxus::js]` binding instead.
//!
//! Prefer `Script` over `link {}` for better integration with SSR and pre-rendering.

use dioxus::prelude::*;

fn main() {
    dioxus::launch(app);
}

// The confetti script defines a global function once it has loaded.
#[dioxus::js("() => globalThis.confetti?.()")]
async fn confetti() -> Result<(), JsCallError>;

fn app() -> Element {
    rsx! {
        // An inline data block: structured data for search engines, never run as code
        document::Script {
            r#type: "application/ld+json",
            r#"{{"@context": "https://schema.org", "@type": "WebPage", "name": "Script example"}}"#
        }

        // External script, loaded with `defer` so it runs after parsing
        document::Script { src: "https://cdn.jsdelivr.net/npm/canvas-confetti@1.9.3/dist/confetti.browser.min.js", defer: true }

        h1 { "Script example" }

        button {
            onclick: move |_| async move {
                // Call out to the confetti library loaded above
                _ = confetti().await;
            },
            "🎉 Confetti"
        }
    }
}
