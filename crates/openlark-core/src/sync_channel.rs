//! Channel plumbing shared by the native and the browser sync engines.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{CellDelta, RemoteSyncEvent};

pub type WakeCallback = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSubscription {
    #[serde(default)]
    pub doc_id: Option<u64>,
    #[serde(default)]
    pub sheet_id: Option<u64>,
    #[serde(default)]
    pub slides_id: Option<u64>,
    #[serde(default)]
    pub base_id: Option<u64>,
    #[serde(default)]
    pub rooms: Vec<String>,
}

#[derive(Clone, Default)]
pub struct SyncHandleConfig {
    pub base_url: String,
    pub bearer_token: Option<String>,
    pub session_cookie: Option<String>,
    pub subscription: SyncSubscription,
    pub on_wake: Option<WakeCallback>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncHandleStatus {
    pub connected_channels: Vec<String>,
    pub doc_id: Option<u64>,
    pub doc_status: String,
    pub caught_up: bool,
    pub queued_events: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChannelKind {
    BinaryDoc(u64),
    JsonSheet(u64),
    JsonSlides(u64),
    JsonBase(u64),
    JsonRoom(String),
}

impl ChannelKind {
    /// Path of the WebSocket endpoint behind this channel.
    pub(crate) fn path(&self) -> String {
        match self {
            ChannelKind::BinaryDoc(id) => format!("/api/sync?protocol=3&docId={id}"),
            ChannelKind::JsonSheet(id) => format!("/api/sheets/{id}/ws"),
            ChannelKind::JsonSlides(id) => format!("/api/slides/{id}/ws"),
            ChannelKind::JsonBase(id) => format!("/api/bases/{id}/sync"),
            ChannelKind::JsonRoom(room) => format!("/api/sync/{room}"),
        }
    }
}

pub(crate) fn desired_channels(sub: &SyncSubscription) -> Vec<(String, ChannelKind)> {
    let mut out = Vec::new();
    if let Some(id) = sub.doc_id {
        out.push((format!("doc:{id}"), ChannelKind::BinaryDoc(id)));
    }
    if let Some(id) = sub.sheet_id {
        out.push((format!("sheet:{id}"), ChannelKind::JsonSheet(id)));
    }
    if let Some(id) = sub.slides_id {
        out.push((format!("slides:{id}"), ChannelKind::JsonSlides(id)));
    }
    if let Some(id) = sub.base_id {
        out.push((format!("base:{id}"), ChannelKind::JsonBase(id)));
    }
    for r in &sub.rooms {
        out.push((format!("room:{r}"), ChannelKind::JsonRoom(r.clone())));
    }
    out
}

pub(crate) fn to_ws_url(base_url: &str, path: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    let ws_base = if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if trimmed.starts_with("ws://") || trimmed.starts_with("wss://") {
        trimmed.to_string()
    } else {
        format!("ws://{trimmed}")
    };
    format!("{ws_base}{path}")
}

pub(crate) fn map_json_event(kind: &ChannelKind, val: Value) -> Option<RemoteSyncEvent> {
    let msg_type = val.get("type").and_then(Value::as_str).unwrap_or("");
    if msg_type == "pong" {
        return None;
    }
    let ev = match kind {
        ChannelKind::JsonSheet(doc_id) => match msg_type {
            "cursor" => {
                let sheet_id = val
                    .get("sheetId")
                    .or_else(|| val.get("worksheetId"))
                    .and_then(Value::as_u64)
                    .unwrap_or(1);
                let a1 = val
                    .get("a1")
                    .and_then(Value::as_str)
                    .unwrap_or("A1")
                    .to_string();
                let peer = val
                    .get("peer")
                    .cloned()
                    .and_then(|p| serde_json::from_value(p).ok())
                    .unwrap_or_default();
                RemoteSyncEvent::SheetCursor {
                    doc_id: *doc_id,
                    sheet_id,
                    peer,
                    a1,
                }
            }
            _ => {
                let sheet_id = val
                    .get("sheetId")
                    .or_else(|| val.get("worksheetId"))
                    .and_then(Value::as_u64)
                    .unwrap_or(1);
                let cells: Vec<CellDelta> = val
                    .get("cells")
                    .or_else(|| val.get("cellDelta"))
                    .cloned()
                    .and_then(|c| serde_json::from_value(c).ok())
                    .unwrap_or_default();
                RemoteSyncEvent::SheetCellsPatched {
                    doc_id: *doc_id,
                    sheet_id,
                    revision: val
                        .get("workbookRevision")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    cells,
                }
            }
        },
        ChannelKind::JsonSlides(doc_id) => match msg_type {
            "presenter" => RemoteSyncEvent::SlidesPresenter {
                doc_id: *doc_id,
                slide_index: val.get("slideIndex").and_then(Value::as_u64).unwrap_or(0) as usize,
                presenting: val
                    .get("presenting")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                presenter: val
                    .get("presenter")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            },
            "cursor" => RemoteSyncEvent::SlidesCursor {
                doc_id: *doc_id,
                slide_index: val.get("slideIndex").and_then(Value::as_u64).unwrap_or(0) as usize,
                peer: val
                    .get("peer")
                    .cloned()
                    .and_then(|p| serde_json::from_value(p).ok())
                    .unwrap_or_default(),
            },
            _ => RemoteSyncEvent::RoomMessage {
                room: format!("slides:{doc_id}"),
                payload: val,
            },
        },
        ChannelKind::JsonBase(doc_id) => RemoteSyncEvent::BaseChanged {
            doc_id: *doc_id,
            table_id: val.get("tableId").and_then(Value::as_u64),
            payload: val,
        },
        ChannelKind::JsonRoom(room) => RemoteSyncEvent::RoomMessage {
            room: room.clone(),
            payload: val,
        },
        ChannelKind::BinaryDoc(doc_id) => RemoteSyncEvent::RoomMessage {
            room: format!("doc:{doc_id}"),
            payload: val,
        },
    };
    Some(ev)
}

/// JSON messages written while a channel is down, replayed once it is back.
#[derive(Default)]
pub(crate) struct JsonOutbox(VecDeque<String>);

impl JsonOutbox {
    const LIMIT: usize = 1024;

    pub(crate) fn push(&mut self, payload: String) {
        // A cursor is worthless by the time the connection returns.
        let is_presence = serde_json::from_str::<Value>(&payload)
            .is_ok_and(|v| v.get("type").and_then(Value::as_str) == Some("cursor"));
        if is_presence {
            return;
        }
        if self.0.len() == Self::LIMIT {
            self.0.pop_front();
        }
        self.0.push_back(payload);
    }

    pub(crate) fn drain(&mut self) -> impl Iterator<Item = String> + '_ {
        self.0.drain(..)
    }
}

/// Events waiting for the UI.
///
/// Document text reaches the UI together with the revision of the last local edit
/// it contains. Text that predates an edit the UI has made since is dropped: the
/// engine always reports again after merging that edit.
#[derive(Default)]
pub(crate) struct EventQueue {
    events: Vec<(Option<u64>, RemoteSyncEvent)>,
    edits: HashMap<u64, u64>,
    /// Documents with a dropped remote change that the next report must mention.
    owed: Vec<u64>,
}

impl EventQueue {
    /// Registers a local edit and returns its revision.
    pub(crate) fn begin_edit(&mut self, doc_id: u64) -> u64 {
        let rev = self.edits.entry(doc_id).or_default();
        *rev += 1;
        *rev
    }

    /// Revision of the latest local edit of `doc_id`.
    pub(crate) fn latest_edit(&self, doc_id: u64) -> u64 {
        self.edits.get(&doc_id).copied().unwrap_or(0)
    }

    pub(crate) fn push(&mut self, edit_rev: Option<u64>, event: RemoteSyncEvent) {
        self.events.push((edit_rev, event));
    }

    pub(crate) fn len(&self) -> usize {
        self.events.len()
    }

    /// Takes all events, keeping only the newest text of every document.
    pub(crate) fn drain(&mut self) -> Vec<RemoteSyncEvent> {
        let mut newest: HashMap<u64, usize> = HashMap::new();
        for (i, (_, ev)) in self.events.iter().enumerate() {
            if let RemoteSyncEvent::DocUpdated { doc_id, .. } = ev {
                newest.insert(*doc_id, i);
            }
        }
        let mut out = Vec::with_capacity(self.events.len());
        for (i, (rev, mut ev)) in std::mem::take(&mut self.events).into_iter().enumerate() {
            let doc = match &ev {
                RemoteSyncEvent::DocSnapshot { doc_id, .. } => Some((*doc_id, true, false)),
                RemoteSyncEvent::DocUpdated { doc_id, remote, .. } => {
                    Some((*doc_id, *remote, newest.get(doc_id) != Some(&i)))
                }
                _ => None,
            };
            if let Some((doc_id, remote, superseded)) = doc {
                if superseded || rev.is_some_and(|r| r < self.latest_edit(doc_id)) {
                    if remote && !self.owed.contains(&doc_id) {
                        self.owed.push(doc_id);
                    }
                    continue;
                }
                if let RemoteSyncEvent::DocUpdated { remote, .. } = &mut ev {
                    *remote |= self.owed.contains(&doc_id);
                }
                self.owed.retain(|d| *d != doc_id);
            }
            out.push(ev);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(md: &str, remote: bool) -> RemoteSyncEvent {
        RemoteSyncEvent::DocUpdated {
            doc_id: 1,
            remote,
            markdown: md.into(),
            seq: 1,
        }
    }

    #[test]
    fn text_older_than_a_local_edit_is_held_back() {
        let mut q = EventQueue::default();
        q.push(Some(0), text("remote", true));
        let rev = q.begin_edit(1);
        assert!(q.drain().is_empty());
        // The merged text still counts as carrying the remote change.
        q.push(Some(rev), text("merged", false));
        assert_eq!(q.drain(), vec![text("merged", true)]);
        q.push(Some(rev), text("a", true));
        q.push(Some(rev), text("b", false));
        assert_eq!(q.drain(), vec![text("b", true)]);
    }

    #[test]
    fn outbox_keeps_changes_but_not_cursors() {
        let mut o = JsonOutbox::default();
        o.push(r#"{"type":"cursor"}"#.into());
        o.push(r#"{"type":"node"}"#.into());
        assert_eq!(o.drain().collect::<Vec<_>>(), [r#"{"type":"node"}"#]);
    }
}
