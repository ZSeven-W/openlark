//! Bit-compatible pure-Rust CRDT engine and binary sync wire protocol for OpenLark.

pub mod doc;
pub mod encoding;
pub mod error;
pub mod fracindex;
pub mod id;
pub mod ops;
pub mod protocol;
pub mod sync;
pub mod table;
pub mod tx;
pub mod undo;

pub use doc::{
    is_expanding_mark, read_only_projection, read_only_projection_view, restore_from_snapshot,
    BlockInfo, BlockLocation, BlockView, Doc, DocView, RichChar, Span, TombstoneStats,
    EXPANDING_MARKS, STATE_TAG, STATE_VERSION_V1, STATE_VERSION_V2,
};
pub use encoding::{
    decode_ops, encode_ops, from_hex, read_op, to_hex, write_op, Reader, Writer, MAGIC,
    TAG_BCREATE, TAG_BDEL, TAG_BMOVE, TAG_BSET, TAG_MARK, TAG_TDEL, TAG_TINS, TAG_TTABLE,
    VERSION,
};
pub use error::CollabError;
pub use fracindex::{is_valid_key, key_between};
pub use id::{cmp_id, eq_id, id_key, parse_key, Anchor, OpId, Side, END_ANCHOR, MAX_SAFE_INT, ROOT};
pub use ops::{op_span, Op};
pub use protocol::{
    decode_client_msg, decode_server_msg, encode_client_msg, encode_server_msg, msg,
    ClientMessage, ServerMessage, SnapshotPayload, SyncMode,
};
pub use sync::{
    OfflineHydrateOptions, Peer, SyncClient, SyncClientOptions, SyncEvent, SyncStatus,
};
pub use table::{
    decode_table_ops, encode_table_ops, valid_table_mark_value, CollabTable, TableAxis,
    TableIdAllocator, TableLimits, TableMarkKey, TableMarkState, TableOp, TableRichChar,
    DEFAULT_TABLE_LIMITS, TABLE_MAGIC, TABLE_VERSION,
};
pub use tx::{
    apply_marks, index_after, reconcile_marks, snapshot_block, BlockSnap, Tx, UndoItem,
};
pub use undo::{
    ExportUndoOptions, InsertionToken, SerializedUndoEntry, UndoManager, UndoManagerSnapshot,
    UndoStepResult,
};
