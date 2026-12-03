//! Error types for the `openlark-collab` CRDT and sync crate.

use thiserror::Error;

/// Unified error type returned by CRDT, binary codec, sync, projection, and table operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CollabError {
    #[error("unexpected end of input")]
    UnexpectedEof,

    #[error("trailing bytes in input")]
    TrailingBytes,

    #[error("varint too long")]
    VarintTooLong,

    #[error("integer exceeds 2^53 - 1")]
    IntegerOverflow,

    #[error("invalid UTF-8 string")]
    InvalidUtf8,

    #[error("bad magic byte: 0x{0:02x}")]
    BadMagic(u8),

    #[error("unsupported version: {0}")]
    UnsupportedVersion(u8),

    #[error("unknown op tag: {0}")]
    UnknownOpTag(u8),

    #[error("bad side value: {0}")]
    BadSide(u8),

    #[error("bad boolean flag: {0}")]
    BadFlag(u8),

    #[error("unknown client message tag: 0x{0:02x}")]
    UnknownClientMessage(u8),

    #[error("unknown server message tag: 0x{0:02x}")]
    UnknownServerMessage(u8),

    #[error("invalid fractional index bounds: {0}")]
    InvalidFractionalIndex(String),

    #[error("invalid client id (must be positive and <= 2^53 - 1): {0}")]
    InvalidClientId(u64),

    #[error("operation clock exceeds safe integer range")]
    ClockOverflow,

    #[error("unknown or deleted block: {0}")]
    UnknownBlock(String),

    #[error("index out of range")]
    IndexOutOfRange,

    #[error("corrupt state blob: {0}")]
    CorruptState(String),

    #[error("unsafe read-only projection: {0}")]
    UnsafeProjection(String),

    #[error("cannot safely restore document state: {0}")]
    RestoreUnrepresentable(String),

    #[error("sync protocol error: {0}")]
    SyncProtocol(String),

    #[error("table error: {0}")]
    Table(String),

    #[error("table resource limit exceeded: {0}")]
    TableLimit(&'static str),

    #[error("invalid hex string")]
    InvalidHex,
}
