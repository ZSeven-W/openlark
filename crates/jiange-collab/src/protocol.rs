//! Binary WebSocket sync wire frames (`0x01..0x16`).

use serde::{Deserialize, Serialize};

use crate::encoding::{Reader, Writer};
use crate::error::CollabError;

/// Sync wire message tag bytes (`spec/protocol.md §Sync`).
pub mod msg {
    pub const HELLO: u8 = 0x01;
    pub const OPS: u8 = 0x02;
    pub const ACK: u8 = 0x03;
    pub const AWARE: u8 = 0x04;
    pub const WELCOME: u8 = 0x11;
    pub const SOPS: u8 = 0x12;
    pub const SACK: u8 = 0x13;
    pub const SAWARE: u8 = 0x14;
    pub const ERROR: u8 = 0x15;
    pub const PROJECTION: u8 = 0x16;
}

/// Negotiated sync replica mode in protocol v3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncMode {
    Edit,
    View,
}

/// Snapshot payload carried inside `ServerMessage::Welcome`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotPayload {
    pub seq: u64,
    pub state: Vec<u8>,
}

/// Client-to-server binary WebSocket frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientMessage {
    Hello {
        doc_id: u64,
        client_id: u64,
        last_seq: u64,
        history_epoch: Option<u64>,
    },
    Ops {
        batch: Vec<u8>,
    },
    Ack {
        seq: u64,
    },
    Aware {
        state: String,
    },
}

/// Server-to-client binary WebSocket frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerMessage {
    Welcome {
        client_id: u64,
        head_seq: u64,
        snapshot: Option<SnapshotPayload>,
        history_epoch: Option<u64>,
        mode: Option<SyncMode>,
    },
    Projection {
        head_seq: u64,
        history_epoch: u64,
        state: Vec<u8>,
    },
    SOps {
        first_seq: u64,
        batch: Vec<u8>,
    },
    SAck {
        first_seq: u64,
        count: u64,
    },
    SAware {
        client_id: u64,
        state: String,
    },
    Error {
        code: String,
        message: String,
    },
}

/// Encodes a client message into its wire frame.
pub fn encode_client_msg(msg_val: &ClientMessage) -> Result<Vec<u8>, CollabError> {
    let mut w = Writer::new();
    match msg_val {
        ClientMessage::Hello {
            doc_id,
            client_id,
            last_seq,
            history_epoch,
        } => {
            w.u8(msg::HELLO);
            w.uvar(*doc_id)?;
            w.uvar(*client_id)?;
            w.uvar(*last_seq)?;
            if let Some(epoch) = history_epoch {
                w.uvar(*epoch)?;
            }
        }
        ClientMessage::Ops { batch } => {
            w.u8(msg::OPS);
            w.blob(batch)?;
        }
        ClientMessage::Ack { seq } => {
            w.u8(msg::ACK);
            w.uvar(*seq)?;
        }
        ClientMessage::Aware { state } => {
            w.u8(msg::AWARE);
            w.str(state)?;
        }
    }
    Ok(w.into_bytes())
}

/// Decodes a client message wire frame.
pub fn decode_client_msg(bytes: &[u8]) -> Result<ClientMessage, CollabError> {
    let mut r = Reader::new(bytes);
    let tag = r.u8()?;
    let decoded = match tag {
        msg::HELLO => {
            let doc_id = r.uvar()?;
            let client_id = r.uvar()?;
            let last_seq = r.uvar()?;
            let history_epoch = if !r.done() { Some(r.uvar()?) } else { None };
            ClientMessage::Hello {
                doc_id,
                client_id,
                last_seq,
                history_epoch,
            }
        }
        msg::OPS => ClientMessage::Ops { batch: r.blob()? },
        msg::ACK => ClientMessage::Ack { seq: r.uvar()? },
        msg::AWARE => ClientMessage::Aware { state: r.str()? },
        _ => return Err(CollabError::UnknownClientMessage(tag)),
    };
    if !r.done() {
        return Err(CollabError::TrailingBytes);
    }
    Ok(decoded)
}

/// Encodes a server message into its wire frame.
pub fn encode_server_msg(msg_val: &ServerMessage) -> Result<Vec<u8>, CollabError> {
    let mut w = Writer::new();
    match msg_val {
        ServerMessage::Welcome {
            client_id,
            head_seq,
            snapshot,
            history_epoch,
            mode,
        } => {
            if mode.is_some() && history_epoch.is_none() {
                return Err(CollabError::SyncProtocol(
                    "welcome mode requires history_epoch".into(),
                ));
            }
            w.u8(msg::WELCOME);
            w.uvar(*client_id)?;
            w.uvar(*head_seq)?;
            match snapshot {
                Some(snap) => {
                    w.u8(1);
                    w.uvar(snap.seq)?;
                    w.blob(&snap.state)?;
                }
                None => w.u8(0),
            }
            if let Some(epoch) = history_epoch {
                w.uvar(*epoch)?;
                if let Some(m) = mode {
                    w.u8(match m {
                        SyncMode::Edit => 0,
                        SyncMode::View => 1,
                    });
                }
            }
        }
        ServerMessage::Projection {
            head_seq,
            history_epoch,
            state,
        } => {
            w.u8(msg::PROJECTION);
            w.uvar(*head_seq)?;
            w.uvar(*history_epoch)?;
            w.blob(state)?;
        }
        ServerMessage::SOps { first_seq, batch } => {
            w.u8(msg::SOPS);
            w.uvar(*first_seq)?;
            w.blob(batch)?;
        }
        ServerMessage::SAck { first_seq, count } => {
            w.u8(msg::SACK);
            w.uvar(*first_seq)?;
            w.uvar(*count)?;
        }
        ServerMessage::SAware { client_id, state } => {
            w.u8(msg::SAWARE);
            w.uvar(*client_id)?;
            w.str(state)?;
        }
        ServerMessage::Error { code, message } => {
            w.u8(msg::ERROR);
            w.str(code)?;
            w.str(message)?;
        }
    }
    Ok(w.into_bytes())
}

/// Decodes a server message wire frame.
pub fn decode_server_msg(bytes: &[u8]) -> Result<ServerMessage, CollabError> {
    let mut r = Reader::new(bytes);
    let tag = r.u8()?;
    let decoded = match tag {
        msg::WELCOME => {
            let client_id = r.uvar()?;
            let head_seq = r.uvar()?;
            let has = r.u8()?;
            if has > 1 {
                return Err(CollabError::BadFlag(has));
            }
            let snapshot = if has == 1 {
                Some(SnapshotPayload {
                    seq: r.uvar()?,
                    state: r.blob()?,
                })
            } else {
                None
            };
            let (history_epoch, mode) = if !r.done() {
                let epoch = r.uvar()?;
                let mode = if !r.done() {
                    let mb = r.u8()?;
                    match mb {
                        0 => Some(SyncMode::Edit),
                        1 => Some(SyncMode::View),
                        _ => return Err(CollabError::BadFlag(mb)),
                    }
                } else {
                    None
                };
                (Some(epoch), mode)
            } else {
                (None, None)
            };
            ServerMessage::Welcome {
                client_id,
                head_seq,
                snapshot,
                history_epoch,
                mode,
            }
        }
        msg::PROJECTION => ServerMessage::Projection {
            head_seq: r.uvar()?,
            history_epoch: r.uvar()?,
            state: r.blob()?,
        },
        msg::SOPS => ServerMessage::SOps {
            first_seq: r.uvar()?,
            batch: r.blob()?,
        },
        msg::SACK => ServerMessage::SAck {
            first_seq: r.uvar()?,
            count: r.uvar()?,
        },
        msg::SAWARE => ServerMessage::SAware {
            client_id: r.uvar()?,
            state: r.str()?,
        },
        msg::ERROR => ServerMessage::Error {
            code: r.str()?,
            message: r.str()?,
        },
        _ => return Err(CollabError::UnknownServerMessage(tag)),
    };
    if !r.done() {
        return Err(CollabError::TrailingBytes);
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_v3_welcome_and_projection() {
        let w = ServerMessage::Welcome {
            client_id: 7,
            head_seq: 12,
            snapshot: Some(SnapshotPayload {
                seq: 12,
                state: vec![0x4a, 0x53, 0x01, 0x00, 0x00],
            }),
            history_epoch: Some(4),
            mode: Some(SyncMode::View),
        };
        let enc = encode_server_msg(&w).unwrap();
        assert_eq!(decode_server_msg(&enc).unwrap(), w);

        let proj = ServerMessage::Projection {
            head_seq: 13,
            history_epoch: 4,
            state: vec![0x4a, 0x53, 0x01, 0x00, 0x00],
        };
        let enc_p = encode_server_msg(&proj).unwrap();
        assert_eq!(decode_server_msg(&enc_p).unwrap(), proj);
    }
}
