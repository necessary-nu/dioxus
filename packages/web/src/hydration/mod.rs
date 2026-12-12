#[cfg(feature = "hydrate")]
mod cursor;
#[cfg(feature = "hydrate")]
mod hydrate;
#[cfg(feature = "fullstack")]
mod suspense;
#[cfg(feature = "hydrate")]
mod walk;

#[cfg(feature = "hydrate")]
#[allow(unused)]
pub use hydrate::*;
#[cfg(feature = "fullstack")]
pub(crate) use suspense::SuspenseHydrationIds;

/// The message sent from the server to the client to hydrate a suspense boundary
#[derive(Debug)]
pub(crate) struct SuspenseMessage {
    #[cfg(feature = "fullstack")]
    /// The path to the suspense boundary. Each element in the path is an index into the children of the suspense boundary (or the root node) in the order they are first created
    suspense_path: Vec<u32>,
    #[cfg(feature = "fullstack")]
    /// The data to hydrate the suspense boundary with
    data: Vec<u8>,
    #[cfg(feature = "fullstack")]
    #[cfg(debug_assertions)]
    /// The type names of the data
    debug_types: Option<Vec<String>>,
    #[cfg(feature = "fullstack")]
    #[cfg(debug_assertions)]
    /// The location of the data in the source code
    debug_locations: Option<Vec<String>>,
}
