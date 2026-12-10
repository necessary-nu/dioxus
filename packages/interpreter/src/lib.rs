#![allow(clippy::empty_docs)]
#![doc = include_str!("../README.md")]
#![doc(html_logo_url = "https://avatars.githubusercontent.com/u/79236386")]
#![doc(html_favicon_url = "https://avatars.githubusercontent.com/u/79236386")]

/// The base class that the JS channel will extend
pub static INTERPRETER_JS: &str = include_str!("./js/core.js");

/// The interpreter extensions for desktop and LiveView: event serialization, and the dispatcher
/// that runs the operations their hosts send.
pub static NATIVE_JS: &str = include_str!("./js/native.js");

#[cfg(all(feature = "binary-protocol", feature = "sledgehammer"))]
mod write_native_mutations;

#[cfg(all(feature = "binary-protocol", feature = "sledgehammer"))]
pub use write_native_mutations::*;

#[cfg(feature = "sledgehammer")]
pub mod unified_bindings;

#[cfg(feature = "sledgehammer")]
pub use unified_bindings::*;

// Common bindings for minimal usage.
#[cfg(all(feature = "minimal_bindings", feature = "webonly"))]
pub mod minimal_bindings {
    use wasm_bindgen::{JsValue, prelude::wasm_bindgen};

    /// Some useful snippets that we use to share common functionality between the different platforms we support.
    ///
    /// This maintains some sort of consistency between web, desktop, and liveview
    #[wasm_bindgen(module = "/src/js/set_attribute.js")]
    extern "C" {
        /// Set the attribute of the node
        pub fn setAttributeInner(node: JsValue, name: &str, value: JsValue, ns: Option<&str>);
    }

    #[wasm_bindgen(module = "/src/js/hydrate.js")]
    extern "C" {
        /// Register a callback that will be called to hydrate a node at the given id with data from the server.
        /// The trailing type/location metadata is only populated in debug builds.
        pub fn register_rehydrate_chunk_for_streaming(
            closure: &wasm_bindgen::closure::Closure<
                dyn FnMut(Vec<u32>, js_sys::Uint8Array, Option<Vec<String>>, Option<Vec<String>>),
            >,
        );

        /// The serialized data the server rendered the page with.
        pub fn initial_hydration_data() -> js_sys::Uint8Array;

        /// The type of each value in the initial data, in debug builds.
        pub fn initial_hydration_debug_types() -> Option<Vec<String>>;

        /// The source location of each value in the initial data, in debug builds.
        pub fn initial_hydration_debug_locations() -> Option<Vec<String>>;
    }

    #[wasm_bindgen(module = "/src/js/patch_console.js")]
    extern "C" {
        pub fn monkeyPatchConsole(ws: JsValue);
    }
}
