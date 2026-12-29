//! Portable, versioned knowledge shared by the UI and service entry points.
//! A workspace snapshot is not proof of identity. Credentials and effective
//! permissions are resolved by the host at the time of a request.
use crate::WorkspaceSnapshot;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub mod agents;
pub mod codegraph;
pub mod evolution;
pub mod media;
pub mod notebooks;
pub mod quality;
pub mod studio;
pub mod teams;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Evidence {
    pub id: String,
    pub doc_id: u64,
    pub title: String,
    pub kind: String,
    pub revision: String,
    pub locator: String,
    pub snippet: String,
    pub reason: String,
    pub score: usize,
    pub audience: String,
    pub stale: bool,
}

impl Default for Evidence {
    fn default() -> Self {
        Self {
            id: String::new(),
            doc_id: 0,
            title: String::new(),
            kind: String::new(),
            revision: String::new(),
            locator: String::new(),
            snippet: String::new(),
            reason: String::new(),
            score: 0,
            audience: "private".into(),
            stale: false,
        }
    }
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn digest(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

fn key(s: &WorkspaceSnapshot, workspace: u64, area: &str) -> Result<String, String> {
    if area.is_empty()
        || area.len() > 80
        || !area
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"-_".contains(&c))
        || !s.workspaces.iter().any(|w| w.id == workspace)
    {
        return Err("Workspace or collection unavailable".into());
    }
    Ok(format!("hub:{workspace}:{area}"))
}

pub fn try_load<T: DeserializeOwned + Default>(
    s: &WorkspaceSnapshot,
    workspace: u64,
    area: &str,
) -> Result<T, String> {
    let Some(raw) = s.projects.get(&key(s, workspace, area)?) else {
        return Ok(T::default());
    };
    serde_json::from_value(raw.clone()).map_err(|_| "Unsupported collection version".into())
}

pub fn load<T: DeserializeOwned + Default>(s: &WorkspaceSnapshot, workspace: u64, area: &str) -> T {
    try_load(s, workspace, area).unwrap_or_default()
}

pub fn save<T: Serialize>(
    s: &mut WorkspaceSnapshot,
    workspace: u64,
    area: &str,
    data: &T,
) -> Result<(), String> {
    let k = key(s, workspace, area)?;
    let value = serde_json::to_value(data).map_err(|_| "Cannot serialize collection")?;
    s.projects.insert(k, value);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projects_are_scoped_and_keys_cannot_alias() {
        let mut s = crate::hosted::workspace(None, "demo".into(), "2026".into());
        save(&mut s, 1, "quality", &vec![1, 2]).unwrap();
        assert!(save(&mut s, 1, "quality:3", &1).is_err());
        assert!(save(&mut s, 2, "quality", &1).is_err());
        assert_eq!(load::<Vec<i32>>(&s, 1, "quality"), vec![1, 2]);
        assert!(load::<Vec<i32>>(&s, 2, "quality").is_empty());
        assert!(try_load::<u64>(&s, 1, "quality").is_err());
        assert_eq!(Evidence::default().audience, "private");
    }
}
