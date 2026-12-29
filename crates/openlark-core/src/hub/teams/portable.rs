//! Only content is portable. Principal bindings and derived indexes never
//! follow a workspace into another account. Keep in sync with web/migration.js.
use crate::WorkspaceSnapshot;
use serde_json::Value;

pub fn portable_area(key: &str) -> bool {
    let mut segments = key.split(':');
    segments.next() == Some("hub")
        && segments
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .is_some_and(|id| id > 0)
        && matches!(
            segments.next(),
            Some(
                "notebooks"
                    | "notebookfiles"
                    | "codegraph"
                    | "studio"
                    | "media"
                    | "quality"
                    | "experience"
                    | "evolution"
            )
        )
        && segments.next().is_none()
}

fn cleanse(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(cleanse),
        Value::Object(object) => {
            object.retain(|name, _| {
                let key = name.replace(['_', '-'], "").to_ascii_lowercase();
                !matches!(
                    key.as_str(),
                    "cache"
                        | "localcache"
                        | "cachedresults"
                        | "accountcache"
                        | "session"
                        | "auth"
                        | "authorizationheader"
                        | "permit"
                        | "permits"
                        | "approvaltoken"
                        | "clientkey"
                        | "idtoken"
                        | "accesstoken"
                        | "refreshtoken"
                        | "apikey"
                        | "token"
                        | "password"
                        | "bearer"
                        | "credential"
                        | "credentials"
                        | "sessiontoken"
                        | "secret"
                        | "clientsecret"
                        | "privatekey"
                        | "ticket"
                        | "grant"
                        | "grants"
                        | "authorization"
                        | "offlineuntil"
                        | "offlinelease"
                        | "agenttoken"
                        | "receiptsecret"
                        | "localpath"
                )
            });
            object.values_mut().for_each(cleanse);
        }
        _ => {}
    }
}

pub fn sanitize_hub(snapshot: &mut WorkspaceSnapshot) {
    sanitize_projects(&mut snapshot.projects)
}

/// Restores are a trust boundary, even when both accounts use owner ID 1.
/// Preserve authored content, never live rollout or review authority.
pub fn sanitize_projects(projects: &mut std::collections::BTreeMap<String, Value>) {
    projects.retain(|key, value| {
        if !key.starts_with("hub:") {
            return !matches!(
                key.as_str(),
                "teams" | "agents" | "teamGrants" | "agentGrants"
            );
        }
        if !portable_area(key) {
            return false;
        }
        cleanse(value);
        let area = key.rsplit(':').next().unwrap_or_default();
        if area == "studio" {
            if let Some(editions) = value.as_array_mut() {
                for edition in editions.iter_mut().filter_map(Value::as_object_mut) {
                    edition.insert("audience".into(), "Research".into());
                }
            }
        }
        if let Some(data) = value.as_object_mut() {
            match area {
                "evolution" | "experience" => {
                    for lesson in data
                        .get_mut("lessons")
                        .and_then(Value::as_array_mut)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_object_mut)
                    {
                        if lesson.get("stage").and_then(Value::as_str) != Some("Retired") {
                            lesson.insert("stage".into(), "Candidate".into());
                        }
                        lesson.remove("verifiedBy");
                        lesson.remove("verified_by");
                    }
                    for patch in data
                        .get_mut("patches")
                        .and_then(Value::as_array_mut)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_object_mut)
                    {
                        patch.insert("state".into(), "Draft".into());
                        for field in [
                            "training",
                            "holdout",
                            "approved_by",
                            "approved_at",
                            "approvedBy",
                            "approvedAt",
                            "percent",
                            "attempts",
                            "misses",
                            "training_hash",
                            "trainingHash",
                            "last_change",
                        ] {
                            patch.remove(field);
                        }
                    }
                    for receipt in data
                        .get_mut("receipts")
                        .and_then(Value::as_array_mut)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_object_mut)
                    {
                        receipt.insert("approval".into(), "".into());
                        receipt.insert("decision".into(), "historical".into());
                        receipt.insert("percent".into(), 0.into());
                    }
                }
                "notebooks" => {
                    for book in data
                        .get_mut("books")
                        .and_then(Value::as_array_mut)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_object_mut)
                    {
                        book.insert("scope".into(), "private".into());
                    }
                }
                "quality" => {
                    data.remove("events");
                    data.remove("report");
                    data.remove("ratings");
                }
                "media" => {
                    data.remove("known");
                    data.remove("mastered");
                    data.remove("misses");
                }
                _ => {}
            }
        }
        true
    });
}
