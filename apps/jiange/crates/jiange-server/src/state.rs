use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use jiange_core::seed::default_snapshot;
use jiange_core::WorkspaceSnapshot;
use tokio::sync::{broadcast, RwLock};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct AppState {
    pub inner: Arc<RwLock<ServerStore>>,
    pub rooms: Arc<RwLock<HashMap<String, broadcast::Sender<String>>>>,
    pub data_file: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct ServerStore {
    pub snapshot: WorkspaceSnapshot,
    pub sessions: HashMap<String, u64>,
    pub passwords: HashMap<String, String>,
    pub next_id: u64,
    pub allow_anonymous_demo: bool,
}

impl AppState {
    pub fn new_memory() -> Self {
        Self::new_with_persistence(None, true)
    }

    pub fn new_with_persistence(data_file: Option<PathBuf>, allow_anonymous_demo: bool) -> Self {
        let snapshot = data_file
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<WorkspaceSnapshot>(&s).ok())
            .unwrap_or_else(default_snapshot);

        let mut passwords = HashMap::new();
        passwords.insert(snapshot.user.email.clone(), "jiange123".to_string());

        Self {
            inner: Arc::new(RwLock::new(ServerStore {
                snapshot,
                sessions: HashMap::new(),
                passwords,
                next_id: 10_000,
                allow_anonymous_demo,
            })),
            rooms: Arc::new(RwLock::new(HashMap::new())),
            data_file,
        }
    }

    pub async fn persist(&self) {
        let Some(path) = &self.data_file else {
            return;
        };
        let snap = {
            let guard = self.inner.read().await;
            guard.snapshot.clone()
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&snap) {
            let _ = std::fs::write(path, json);
        }
    }

    pub async fn room_sender(&self, room: &str) -> broadcast::Sender<String> {
        let mut rooms = self.rooms.write().await;
        rooms
            .entry(room.to_string())
            .or_insert_with(|| broadcast::channel(128).0)
            .clone()
    }

    pub async fn broadcast_room(&self, room: &str, payload: serde_json::Value) {
        let tx = self.room_sender(room).await;
        let _ = tx.send(payload.to_string());
    }
}

impl ServerStore {
    pub fn alloc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn create_session(&mut self, user_id: u64) -> String {
        let token = Uuid::new_v4().simple().to_string();
        self.sessions.insert(token.clone(), user_id);
        token
    }
}
