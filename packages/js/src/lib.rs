#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

mod error;
pub use error::JsError;

#[cfg(not(target_arch = "wasm32"))]
pub mod bridge;
