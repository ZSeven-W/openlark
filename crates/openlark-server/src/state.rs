use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use openlark_core::WorkspaceSnapshot;
use tokio::sync::{broadcast, RwLock};

use crate::collab_hub::CollabHub;
use crate::db::Db;
use crate::jobs::JobSchedulerConfig;
use crate::security::{new_session_token, AuthRateLimiter, MetricsRegistry};
use crate::storage::{startup_instant, BlobBackend, ClusterBusBackend, ClusterConfig};

#[derive(Clone)]
pub struct AppState {
    pub inner: Arc<RwLock<ServerStore>>,
    pub rooms: Arc<RwLock<HashMap<String, broadcast::Sender<String>>>>,
    pub data_file: Option<PathBuf>,
    pub db: Db,
    pub collab_hub: Arc<CollabHub>,
    pub rate_limiter: AuthRateLimiter,
    pub metrics: Arc<MetricsRegistry>,
    pub http_client: reqwest::Client,
    pub blob_store: Arc<BlobBackend>,
    pub cluster_config: ClusterConfig,
    pub cluster_bus: Arc<ClusterBusBackend>,
    pub job_config: JobSchedulerConfig,
    pub started_at: Instant,
    #[cfg(feature = "noema")]
    pub noema_bridge: Option<Arc<openlark_core::noema::NativeNoemaBridge>>,
}

#[derive(Clone)]
pub struct ServerStore {
    pub snapshot: WorkspaceSnapshot,
    pub sessions: HashMap<String, u64>,
    pub passwords: HashMap<String, String>,
    pub next_id: u64,
    pub allow_anonymous_demo: bool,
    pub db: Db,
}

impl AppState {
    pub fn new_memory() -> Self {
        Self::new_with_persistence(None, true)
    }

    pub fn new_with_data_dir(data_dir: PathBuf, allow_anonymous_demo: bool) -> Self {
        Self::new_with_persistence(Some(data_dir), allow_anonymous_demo)
    }

    pub fn new_with_persistence(data_file: Option<PathBuf>, allow_anonymous_demo: bool) -> Self {
        let db = match &data_file {
            Some(path) => Db::open_path(path).expect("open openlark SQLite database"),
            None => Db::open_memory().expect("open openlark in-memory SQLite database"),
        };

        let snapshot = db.load_snapshot().expect("load initial workspace snapshot");
        let next_id = db.reconcile_next_id().unwrap_or(10_000);
        let mut passwords = HashMap::new();
        if let Ok(Some(rec)) = db.user_by_email(&snapshot.user.email) {
            passwords.insert(rec.user.email, rec.password_hash);
        }

        let http_client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let blob_store = Arc::new(BlobBackend::from_env(db.clone(), http_client.clone()));
        let cluster_config = ClusterConfig::from_env();
        let cluster_bus = Arc::new(ClusterBusBackend::from_config(&cluster_config));
        let collab_hub = Arc::new(CollabHub::new_with_cluster_bus(cluster_bus.clone()));
        let job_config = JobSchedulerConfig::from_env();
        #[cfg(feature = "noema")]
        let noema_bridge = {
            let root = std::env::var("NOEMA_ROOT")
                .ok()
                .map(PathBuf::from)
                .or_else(|| {
                    data_file
                        .as_ref()
                        .and_then(|p| p.parent().map(|d| d.join("noema")))
                });
            root.and_then(|dir| {
                openlark_core::noema::NativeNoemaBridge::open(dir, &snapshot.user.name)
                    .ok()
                    .map(Arc::new)
            })
        };

        Self {
            inner: Arc::new(RwLock::new(ServerStore {
                snapshot,
                sessions: HashMap::new(),
                passwords,
                next_id,
                allow_anonymous_demo,
                db: db.clone(),
            })),
            rooms: Arc::new(RwLock::new(HashMap::new())),
            data_file,
            db,
            collab_hub,
            rate_limiter: AuthRateLimiter::new(),
            metrics: Arc::new(MetricsRegistry::default()),
            http_client,
            blob_store,
            cluster_config,
            cluster_bus,
            job_config,
            started_at: startup_instant(),
            #[cfg(feature = "noema")]
            noema_bridge,
        }
    }

    pub async fn persist(&self) {
        // Written under the read lock: otherwise an older copy could reach the
        // database after a newer one.
        let guard = self.inner.read().await;
        let _ = self.db.persist_full_snapshot_internal(&guard.snapshot, None);
    }

    pub fn reload_from_db_blocking(&self) -> Result<(), String> {
        let snap = self.db.load_snapshot()?;
        let next_id = self.db.reconcile_next_id()?;
        if let Ok(mut guard) = self.inner.try_write() {
            guard.snapshot = snap;
            guard.next_id = next_id;
        }
        Ok(())
    }

    pub async fn reload_from_db(&self) -> Result<(), String> {
        let snap = self.db.load_snapshot()?;
        let next_id = self.db.reconcile_next_id()?;
        let mut guard = self.inner.write().await;
        guard.snapshot = snap;
        guard.next_id = next_id;
        Ok(())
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
        let id = self.db.alloc_id().unwrap_or_else(|_| {
            self.next_id += 1;
            self.next_id
        });
        self.next_id = self.next_id.max(id);
        id
    }

    pub fn create_session(&mut self, user_id: u64) -> String {
        let (token, hash) = new_session_token();
        let _ = self.db.create_session(
            &hash,
            user_id,
            "unknown",
            "127.0.0.1",
            "openlark-client",
            7 * 24 * 3600,
        );
        self.sessions.insert(token.clone(), user_id);
        token
    }
}
