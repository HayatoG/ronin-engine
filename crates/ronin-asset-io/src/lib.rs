//! Runtime reader for the versioned Ronin interchange profile.
mod decode;
pub use decode::decode;

mod manifest;
pub use manifest::{encode_manifest, load};
