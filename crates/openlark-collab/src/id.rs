//! Operation identifiers, Lamport ordering, and Peritext character anchors.

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::CollabError;

/// Maximum safe integer (2^53 - 1), matching JS `Number.MAX_SAFE_INTEGER` and Go wire limits.
pub const MAX_SAFE_INT: u64 = (1u64 << 53) - 1;

/// Operation identifier: `(client, clock)`. `clock` is a Lamport timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OpId {
    pub client: u64,
    pub clock: u64,
}

/// Virtual root of the block tree and of every text sequence.
pub const ROOT: OpId = OpId { client: 0, clock: 0 };

/// 0 = before the character, 1 = after the character.
pub type Side = u8;

/// Anchor pointing just before (`side == 0`) or just after (`side == 1`) a character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Anchor {
    #[serde(rename = "char")]
    pub char_id: OpId,
    pub side: Side,
}

/// End-of-text sentinel anchor. A mark ending here keeps growing as text is appended.
pub const END_ANCHOR: Anchor = Anchor {
    char_id: ROOT,
    side: 0,
};

impl OpId {
    /// Formats this ID as `"client:clock"`.
    pub fn key(self) -> String {
        format!("{}:{}", self.client, self.clock)
    }
}

impl fmt::Display for OpId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.client, self.clock)
    }
}

impl FromStr for OpId {
    type Err = CollabError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        parse_key(s).ok_or_else(|| CollabError::CorruptState(format!("invalid OpId: {s}")))
    }
}

impl Ord for OpId {
    fn cmp(&self, other: &Self) -> Ordering {
        cmp_id(*self, *other)
    }
}

impl PartialOrd for OpId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Total order used for LWW registers and sibling ordering: `clock` first, then `client`.
pub fn cmp_id(a: OpId, b: OpId) -> Ordering {
    a.clock.cmp(&b.clock).then_with(|| a.client.cmp(&b.client))
}

/// Returns `true` when two `OpId`s are identical.
pub fn eq_id(a: OpId, b: OpId) -> bool {
    a == b
}

/// Formats an `OpId` as `"client:clock"`.
pub fn id_key(id: OpId) -> String {
    id.key()
}

/// Parses a `"client:clock"` string into an `OpId` without accepting leading/trailing junk.
pub fn parse_key(k: &str) -> Option<OpId> {
    let (c, ck) = k.split_once(':')?;
    let client = c.parse::<u64>().ok()?;
    let clock = ck.parse::<u64>().ok()?;
    if client.to_string() != c || clock.to_string() != ck {
        return None;
    }
    Some(OpId { client, clock })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering_is_clock_then_client() {
        assert_eq!(
            cmp_id(OpId { client: 10, clock: 1 }, OpId { client: 1, clock: 2 }),
            Ordering::Less
        );
        assert_eq!(
            cmp_id(OpId { client: 1, clock: 2 }, OpId { client: 2, clock: 2 }),
            Ordering::Less
        );
        assert_eq!(
            cmp_id(OpId { client: 2, clock: 2 }, OpId { client: 2, clock: 2 }),
            Ordering::Equal
        );
    }

    #[test]
    fn key_roundtrip() {
        let id = OpId { client: 7, clock: 42 };
        assert_eq!(id_key(id), "7:42");
        assert_eq!(parse_key("7:42"), Some(id));
        assert_eq!(parse_key("07:42"), None);
        assert_eq!(parse_key("bad"), None);
    }
}
