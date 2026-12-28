//! Stable identities are distinct from transient ECS slots and rendering handles.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt::{Display, Formatter};

macro_rules! id {
    ($id:ident) => {
        #[derive(
            Debug, Clone, Hash, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
        )]
        #[serde(transparent)]
        pub struct $id(pub String);
        impl From<&str> for $id {
            fn from(s: &str) -> Self {
                Self(s.into())
            }
        }
        impl From<String> for $id {
            fn from(s: String) -> Self {
                Self(s)
            }
        }
        impl AsRef<str> for $id {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }
        impl std::borrow::Borrow<str> for $id {
            fn borrow(&self) -> &str {
                &self.0
            }
        }
        impl Display for $id {
            fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}
id!(AssetId);
id!(RevisionId);
id!(PartId);
id!(EntityId);
pub type Tick = u64;

mod clock;
mod digest;
mod input;
pub mod presentation;
mod rng;
pub use clock::{FixedClock, FrameAdvance};
pub use digest::{PairPrefix, digest};
pub use input::{InputEdges, InputFrame};
pub use rng::SeededRng;
