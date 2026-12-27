//! Independent gameplay streams with portable checkpoint state.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SeededRng {
    state: u64,
}

impl SeededRng {
    /// Derive each starting point from the seed and exact UTF-8 stream name.
    /// Stream construction order and consumption in other systems are irrelevant.
    pub fn new(seed: u64, stream: &str) -> Self {
        let mut hash = blake3::Hasher::new();
        hash.update(b"ronin.rng.splitmix64.v1\0");
        hash.update(&seed.to_le_bytes());
        hash.update(stream.as_bytes());
        let mut initial = [0; 8];
        initial.copy_from_slice(&hash.finalize().as_bytes()[..8]);
        Self {
            state: u64::from_le_bytes(initial),
        }
    }
    /// SplitMix64 for repeatable game logic.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut word = self.state;
        word = (word ^ (word >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        word = (word ^ (word >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        word ^ (word >> 31)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stream_order_and_checkpoint_restore_are_independent() {
        let mut a = SeededRng::new(42, "game");
        let mut b = SeededRng::new(42, "effects");
        let mut reference = SeededRng::new(42, "game");
        assert_ne!(a, b);
        assert_ne!(a, SeededRng::new(43, "game"));
        for _ in 0..3600 {
            b.next_u64();
            assert_eq!(a.next_u64(), reference.next_u64());
            b.next_u64();
        }
        let mut restored: SeededRng =
            serde_json::from_slice(&serde_json::to_vec(&a).unwrap()).unwrap();
        assert_eq!(a.next_u64(), restored.next_u64());
        assert_eq!(SeededRng { state: 0 }.next_u64(), 0xe220_a839_7b1d_cdaf);
    }
}
