//! Count successful hosted operations without inspecting payloads or recording
//! access logs, file IDs, bearer credentials or document text.
use super::*;
use axum::{extract::Request, middleware::Next};
use mysql::prelude::Queryable;
use std::collections::HashMap;
use tokio::sync::mpsc::{self, Sender};

type Bucket = (String, Space, u8);
type Event = (Bucket, usize);

#[derive(Clone)]
pub(super) struct Counts {
    key: Space,
    queue: Sender<Event>,
}
fn classify(method: &str, path: &str, client: u8, query: Option<&str>) -> Option<usize> {
    match (method, path) {
        ("GET", "/api/cloud/snapshot")
            if (client == 1 && query == Some("view=home")) || (client == 2 && query.is_none()) =>
        {
            Some(0)
        }
        ("PATCH" | "PUT", "/api/cloud/snapshot") => Some(1),
        ("POST", "/api/cloud/files") => Some(2),
        ("GET", p) if p.starts_with("/api/cloud/files/") => Some(3),
        _ => None,
    }
}
pub async fn count(State(c): State<Counts>, req: Request, next: Next) -> Response {
    let h = req.headers();
    let client = match h.get("x-openlark-client").and_then(|v| v.to_str().ok()) {
        Some("web") => 1,
        Some("desktop") => 2,
        _ => 0,
    };
    let event = classify(
        req.method().as_str(),
        req.uri().path(),
        client,
        req.uri().query(),
    )
    .filter(|_| client != 0)
    .and_then(|slot| identity(&c.key, h).ok().map(|space| (slot, space)));
    let res = next.run(req).await;
    if let Some((slot, space)) = event.filter(|_| res.status().is_success()) {
        // Separate from the account key, enabling aggregate distinct counts.
        let actor: Space = mac(&c.key, &format!("activity/v1/{}", hex::encode(space)))
            .finalize()
            .into_bytes()
            .into();
        let day = (chrono::Utc::now() + chrono::Duration::hours(8))
            .format("%Y-%m-%d")
            .to_string();
        let _ = c.queue.try_send(((day, actor, client), slot));
    }
    res
}

impl Counts {
    pub fn start(db: db::Db, key: Space) -> Self {
        let (queue, mut rx) = mpsc::channel::<Event>(4096);
        tokio::spawn(async move {
            let mut last_purge = 0;
            while let Some(first) = rx.recv().await {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                let mut sums: HashMap<Bucket, [u64; 4]> = HashMap::new();
                let (k, i) = first;
                sums.entry(k).or_default()[i] += 1;
                for _ in 0..4095 {
                    let Ok((k, i)) = rx.try_recv() else { break };
                    sums.entry(k).or_default()[i] += 1;
                }
                let purge = now().saturating_sub(last_purge) > 86400;
                let saved=db.run(move|conn|{
                    conn.exec_batch(
                        "INSERT INTO ol_web_daily(day,actor,client,opens,saves,uploads,downloads)
                         VALUES (?,?,?,?,?,?,?) ON DUPLICATE KEY UPDATE opens=opens+?,
                         saves=saves+?,uploads=uploads+?,downloads=downloads+?",
                        sums.into_iter().map(|((day,actor,client),[a,b,c,d])|
                            (day,actor.to_vec(),client,a,b,c,d,a,b,c,d))
                    ).map_err(db::db_error)?;
                    if purge {
                        conn.query_drop("DELETE FROM ol_web_daily WHERE day < DATE(UTC_TIMESTAMP()+INTERVAL 8 HOUR)-INTERVAL 89 DAY").map_err(db::db_error)?;
                    }
                    Ok(())
                }).await;
                if saved.is_err() {
                    eprintln!("Activity counters temporarily unavailable");
                } else if purge {
                    last_purge = now();
                }
            }
        });
        Self { key, queue }
    }
}

#[test]
fn visits_do_not_count_background_polls_or_public_shares() {
    for (verb, path, client, query, want) in [
        ("GET", "/api/cloud/snapshot", 1, Some("view=home"), Some(0)),
        ("GET", "/api/cloud/snapshot", 1, None, None),
        ("GET", "/api/cloud/snapshot", 2, None, Some(0)),
        ("GET", "/api/cloud/quota", 2, None, None),
        ("POST", "/api/public/share", 1, None, None),
        ("POST", "/api/cloud/snapshot", 1, None, None),
        ("PATCH", "/api/cloud/snapshot", 1, None, Some(1)),
        ("POST", "/api/cloud/files", 2, None, Some(2)),
        ("GET", "/api/cloud/files/1", 1, None, Some(3)),
    ] {
        assert_eq!(classify(verb, path, client, query), want);
    }
}
