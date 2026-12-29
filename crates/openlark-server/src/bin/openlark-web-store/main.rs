//! Separate Web persistence API. It never exposes the desktop demo workspace.
mod activity;
mod agents;
mod teams;
mod auth;
mod db;
mod delivery;
mod device;
mod feedback;
mod files;
mod links;
mod vault;
mod workspace;
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use hmac::{Hmac, Mac};
use opendal::{services::Oss, Operator};
use openlark_core::model::WorkspaceSnapshot;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;
use std::{
    env, fs,
    net::SocketAddr,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

type Space = [u8; 32];
type Result<T> = std::result::Result<T, Error>;
#[derive(Debug)]
enum Error {
    Config,
    Storage,
    Data,
    Unauthorized,
    BadInput,
    Conflict,
    Missing,
    Busy,
    Quota,
    TooLarge,
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = match self {
            Error::Unauthorized => StatusCode::UNAUTHORIZED,
            Error::BadInput => StatusCode::BAD_REQUEST,
            Error::Conflict => StatusCode::CONFLICT,
            Error::Missing => StatusCode::NOT_FOUND,
            Error::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Error::Quota => StatusCode::INSUFFICIENT_STORAGE,
            Error::Busy => StatusCode::TOO_MANY_REQUESTS,
            _ => StatusCode::SERVICE_UNAVAILABLE,
        };
        (status, Json(json!({"error":status.as_u16()}))).into_response()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    listen: SocketAddr,
    mysql_host: String,
    mysql_port: u16,
    mysql_db: String,
    mysql_user: String,
    mysql_password: String,
    mysql_ca: Option<String>,
    #[serde(default)]
    allow_non_tls_mysql: bool,
    oss_endpoint: String,
    oss_bucket: String,
    oss_id: String,
    oss_secret: String,
    vault_key: String,
    ticket_key: String,
}

struct Storage {
    db: db::Db,
    oss: Operator,
    vault: vault::Vault,
    ticket_key: Space,
    transfers: tokio::sync::Semaphore,
}

fn secret(value: &str) -> Result<Space> {
    hex::decode(value)
        .ok()
        .and_then(|k| k.try_into().ok())
        .ok_or(Error::Config)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn mac(key: &Space, msg: &str) -> Hmac<Sha256> {
    let mut m = Hmac::<Sha256>::new_from_slice(key).expect("32-byte key");
    m.update(msg.as_bytes());
    m
}

fn ticket(key: &Space, space: &Space) -> String {
    let data = format!("{}.{}", hex::encode(space), now());
    format!(
        "{data}.{}",
        hex::encode(mac(key, &data).finalize().into_bytes())
    )
}

// Only the regional session verifier can issue a short-lived internal ticket.
// Both gateways replace the request header, and the data hop requires mTLS.
fn identity(key: &Space, h: &HeaderMap) -> Result<Space> {
    let value = h
        .get("x-openlark-ticket")
        .and_then(|v| v.to_str().ok())
        .ok_or(Error::Unauthorized)?;
    let (data, sig) = value.rsplit_once('.').ok_or(Error::Unauthorized)?;
    mac(key, data)
        .verify_slice(&hex::decode(sig).map_err(|_| Error::Unauthorized)?)
        .map_err(|_| Error::Unauthorized)?;
    let (s, t) = data.split_once('.').ok_or(Error::Unauthorized)?;
    if now().abs_diff(t.parse::<u64>().map_err(|_| Error::Unauthorized)?) > 120 {
        return Err(Error::Unauthorized);
    }
    secret(s).map_err(|_| Error::Unauthorized)
}

async fn quota(State(a): State<Arc<Storage>>, h: HeaderMap) -> Result<Json<Value>> {
    let space = identity(&a.ticket_key, &h)?;
    Ok(Json(
        json!({"used":a.db.usage(space).await?,"limit":db::FREE_BYTES}),
    ))
}

#[derive(Deserialize)]
struct LoadQuery {
    view: Option<String>,
}

// The authenticated home only needs navigation metadata. Do not put document
// bodies, cell values, conversations, or personal profile data in this response.
fn home_index(snapshot: Option<&WorkspaceSnapshot>, revision: u64, used: u64) -> Value {
    let docs = snapshot.map(|s| s.docs.as_slice()).unwrap_or_default();
    let workspaces = snapshot
        .map(|s| s.workspaces.as_slice())
        .unwrap_or_default();
    json!({
        "revision": revision, "used": used, "limit": db::FREE_BYTES,
        "docs": docs, "workspaces": workspaces, "visits":snapshot.map(|s| &s.visits), "changes":true,
        "memoryCount": snapshot.map_or(0, |s| s.noema.active_memories().len()),
        "hasReferences": snapshot.is_some_and(|s| s.projects.contains_key("references")),
    })
}

async fn load(
    State(a): State<Arc<Storage>>,
    h: HeaderMap,
    Query(query): Query<LoadQuery>,
) -> Result<Json<Value>> {
    let space = identity(&a.ticket_key, &h)?;
    let used = a.db.usage(space).await?;
    let (revision, snapshot) = workspace::load(&a, space).await?;
    match query.view.as_deref() {
        Some("home") => Ok(Json(home_index(snapshot.as_ref(), revision, used))),
        None => Ok(Json(json!({
            "revision": revision,"snapshot":snapshot,"used":used,"limit":db::FREE_BYTES
        }))),
        _ => Err(Error::BadInput),
    }
}

#[test]
fn index_is_read_only_metadata_for_existing_and_new_accounts() {
    let mut snapshot = openlark_core::seed::default_snapshot();
    snapshot.doc_contents[0].markdown = "private body".repeat(50000);
    let index = home_index(Some(&snapshot), 8, 690000);
    assert_eq!(index["docs"].as_array().unwrap().len(), snapshot.docs.len());
    assert_eq!(index["revision"], 8);
    assert_eq!(index["used"], 690000);
    assert!(index.get("snapshot").is_none());
    assert!(index.get("sheets").is_none());
    assert!(!index.to_string().contains("private body"));
    assert_eq!(home_index(None, 0, 0)["docs"], json!([]));
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    revision: u64,
    snapshot: Value,
}

impl Save {
    fn is_legacy(&self) -> bool {
        self.revision > 0 && self.snapshot.get("projects").is_none()
    }

    fn decode(self, existing: Option<WorkspaceSnapshot>) -> Result<WorkspaceSnapshot> {
        let legacy = self.is_legacy();
        let mut snapshot: WorkspaceSnapshot =
            serde_json::from_value(self.snapshot).map_err(|_| Error::BadInput)?;
        if legacy {
            // Older full-snapshot writers don't know about project metadata.
            // A missing field must not erase references, assets or automations.
            snapshot.projects = existing.ok_or(Error::Conflict)?.projects;
        }
        Ok(snapshot)
    }
}

async fn save(State(a): State<Arc<Storage>>, h: HeaderMap, body: Bytes) -> Result<Json<Value>> {
    let space = identity(&a.ticket_key, &h)?;
    let incoming: Save = serde_json::from_slice(&body).map_err(|_| Error::BadInput)?;
    let rev = incoming.revision;
    let existing = if incoming.is_legacy() {
        let (current, snapshot) = workspace::load(&a, space).await?;
        if current != rev {
            return Err(Error::Conflict);
        }
        snapshot
    } else {
        None
    };
    workspace::save(&a, space, rev, incoming.decode(existing)?, None).await
}

#[test]
fn legacy_writers_cannot_drop_projects() {
    let mut current = openlark_core::seed::default_snapshot();
    let empty = serde_json::to_value(&current).unwrap();
    current.projects.insert("references".into(), json!({"example": 1}));
    let mut legacy = empty.clone();
    legacy.as_object_mut().unwrap().remove("projects");
    let restored = Save {revision: 1, snapshot: legacy}.decode(Some(current.clone())).unwrap();
    assert_eq!(restored.projects, current.projects);
    let explicit = Save {revision: 1, snapshot: empty}.decode(None).unwrap();
    assert!(explicit.projects.is_empty());
}

async fn serve(listen: SocketAddr, router: Router) -> Result<()> {
    if !listen.ip().is_loopback() {
        return Err(Error::Config);
    }
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .map_err(|_| Error::Config)?;
    axum::serve(listener, router)
        .await
        .map_err(|_| Error::Storage)
}

#[tokio::main]
async fn main() -> Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut args = env::args().skip(1);
    let mode = args.next().ok_or(Error::Config)?;
    let raw = fs::read(args.next().ok_or(Error::Config)?).map_err(|_| Error::Config)?;
    if mode == "device" {
        return device::run(&raw).await;
    }
    if mode == "sso" {
        return auth::run(&raw).await;
    }
    let cfg: Config = serde_json::from_slice(&raw).map_err(|_| Error::Config)?;
    let db = db::Db::new(&cfg)?;
    if mode == "init" {
        db.initialize().await?;
        return db.ready().await;
    }
    if mode == "feedback" {
        let limit = args
            .next()
            .map(|v| v.parse::<u32>())
            .transpose()
            .map_err(|_| Error::Config)?
            .unwrap_or(30);
        return feedback::inbox(db, vault::Vault::new(&secret(&cfg.vault_key)?)?, limit).await;
    }
    if mode != "store"
        || !cfg.oss_endpoint.starts_with("https://")
        || cfg.oss_id.is_empty()
        || cfg.oss_secret.is_empty()
    {
        return Err(Error::Config);
    }
    opendal::install_default();
    let oss = Operator::new(
        Oss::default()
            .bucket(&cfg.oss_bucket)
            .endpoint(&cfg.oss_endpoint)
            .access_key_id(&cfg.oss_id)
            .access_key_secret(&cfg.oss_secret)
            .disable_config_load(),
    )
    .map_err(|_| Error::Config)?;
    let storage = Arc::new(Storage {
        db,
        oss,
        vault: vault::Vault::new(&secret(&cfg.vault_key)?)?,
        ticket_key: secret(&cfg.ticket_key)?,
        transfers: tokio::sync::Semaphore::new(4),
    });
    storage.db.ready().await?;
    let app = Router::new()
        .merge(agents::router())
        .route("/api/cloud/quota", get(quota))
        .route(
            "/api/cloud/feedback",
            axum::routing::post(feedback::submit).layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/readyz",
            get(|State(a): State<Arc<Storage>>| async move { a.db.ready().await.map(|_| "ok") }),
        )
        .route(
            "/api/cloud/snapshot",
            get(load)
                .put(save)
                .patch(workspace::patch)
                .post(workspace::command)
                .layer(DefaultBodyLimit::max(66 * 1024 * 1024))
                // Grant creation returns a credential once via this owner route.
                .layer(axum::middleware::map_response(agents::private_response)),
        )
        .route(
            "/api/public/share",
            axum::routing::post(links::access).layer(DefaultBodyLimit::max(5 * 1024 * 1024)),
        )
        .route(
            "/api/cloud/files",
            get(files::list)
                .post(files::upload)
                .layer(DefaultBodyLimit::max(20 * 1024 * 1024)),
        )
        .route(
            "/api/cloud/files/{id}",
            get(files::download).delete(files::remove),
        )
        .layer(axum::middleware::from_fn_with_state(
            activity::Counts::start(storage.db.clone(), storage.ticket_key),
            activity::count,
        ))
        .with_state(storage);
    serve(cfg.listen, app).await
}

#[test]
fn signed_identity_only() {
    let mut h = HeaderMap::new();
    assert!(identity(&[1; 32], &h).is_err());
    h.insert(
        "x-openlark-ticket",
        ticket(&[1; 32], &[2; 32]).parse().unwrap(),
    );
    assert_eq!(identity(&[1; 32], &h).unwrap(), [2; 32]);
    assert!(identity(&[3; 32], &h).is_err());
}
