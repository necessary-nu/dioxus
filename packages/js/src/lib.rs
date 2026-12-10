#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

mod channel;
mod error;
mod handle;

pub use channel::{JsReceiver, JsSender, JsSink, JsStream};
pub use error::JsCallError;
pub use handle::JsHandle;

#[cfg(not(target_arch = "wasm32"))]
pub mod bridge;

#[cfg(not(target_arch = "wasm32"))]
#[path = "native.rs"]
mod platform;

#[cfg(target_arch = "wasm32")]
#[path = "web.rs"]
mod platform;

pub use dioxus_js_macro::js;

/// What `#[js]` expands to. Not a public API.
#[doc(hidden)]
pub mod __private {
    pub use crate::platform::*;

    #[cfg(not(target_arch = "wasm32"))]
    pub use crate::bridge::JsModule;

    #[cfg(target_arch = "wasm32")]
    pub use wasm_bindgen;
}
