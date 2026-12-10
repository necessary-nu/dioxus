use std::fmt::{self, Display};

/// Why a call into JavaScript failed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum JsCallError {
    /// The renderer has no JavaScript engine, as with native (Blitz) and server rendering.
    Unsupported,

    /// The JavaScript threw. Holds the exception's message.
    Exception(String),

    /// A value could not be converted between Rust and JavaScript: an argument did not serialize, or
    /// the result did not match the binding's Rust return type.
    Conversion(String),

    /// The page went away before it answered.
    Disconnected,
}

impl Display for JsCallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JsCallError::Unsupported => f.write_str("this renderer cannot run JavaScript"),
            JsCallError::Exception(message) => write!(f, "JavaScript threw: {message}"),
            JsCallError::Conversion(message) => {
                write!(
                    f,
                    "could not convert between Rust and JavaScript: {message}"
                )
            }
            JsCallError::Disconnected => f.write_str("the page disconnected before answering"),
        }
    }
}

impl std::error::Error for JsCallError {}
