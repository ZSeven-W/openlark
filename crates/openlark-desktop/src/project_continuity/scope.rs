//! Never infer a catalog identity from a clipped snapshot. Every hosted
//! project has the same display owner ID after clipping.
use super::*;
use crate::cloud_api::Region;

pub(crate) enum Scope {
    Hosted,
    Pinned(Region, String),
    Embedded(PathBuf),
    SelfHosted(String),
    Denied,
}

impl Scope {
    pub(super) fn resolve(
        self,
        op: &str,
        session: Option<&Session>,
        snapshot: &WorkspaceSnapshot,
    ) -> Result<String> {
        let pinned = match &self {
            Self::Pinned(region, _) if op == "extract" => region.pinned_account().ok(),
            _ => None,
        };
        self.authorize(
            op,
            session.map(|s| s.account.as_str()),
            pinned.as_deref(),
            snapshot,
        )
    }
    fn authorize(
        &self,
        op: &str,
        live: Option<&str>,
        device: Option<&str>,
        snapshot: &WorkspaceSnapshot,
    ) -> Result<String> {
        let reject = || "No verified backup scope for this account".to_owned();
        let valid = |id: &str| id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit());
        let local = match self {
            Self::Hosted => {
                return live
                    .filter(|id| valid(id))
                    .map(str::to_owned)
                    .ok_or_else(reject)
            }
            Self::Pinned(_, id) => {
                // Offline mode can read only files from the selected, verified
                // package. Never expose the account key, other backups or plans.
                if op == "extract" && live.is_none() && valid(id) && device == Some(id.as_str()) {
                    return Ok(id.clone());
                }
                return Err(reject());
            }
            Self::Embedded(db) => {
                let canonical = db.canonicalize().map_err(|_| reject())?;
                if !canonical.is_file() {
                    return Err(reject());
                }
                format!("embedded/{}", canonical.to_str().ok_or_else(reject)?)
            }
            Self::SelfHosted(server) => {
                let url = reqwest::Url::parse(server).map_err(|_| reject())?;
                let name = url.host_str().ok_or_else(reject)?.trim_end_matches('.');
                if url.scheme() != "https"
                    || !url.username().is_empty()
                    || url.password().is_some()
                    || url.query().is_some()
                    || url.fragment().is_some()
                    || name == "localhost"
                    || name.ends_with(".localhost")
                    || name
                        .trim_matches(['[', ']'])
                        .parse::<std::net::IpAddr>()
                        .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
                    || Region::hosted(Some(url.as_str())).is_some()
                    || snapshot.user.email.trim().is_empty()
                {
                    return Err(reject());
                }
                format!("server/{}", url.as_str().trim_end_matches('/'))
            }
            Self::Denied => return Err(reject()),
        };
        if live.is_some() || device.is_some() || snapshot.user.id == 0 {
            return Err(reject());
        }
        let identity = serde_json::to_vec(&(
            "openlark-local-v2",
            local,
            snapshot.user.id,
            snapshot.user.email.trim().to_lowercase(),
        ))
        .map_err(|_| reject())?;
        Ok(hex::encode(Sha256::digest(identity)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_clipped_owners_never_share_catalog_or_keys() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let identical = openlark_core::hosted::workspace(None, "Kay".into(), "today".into());
        assert_eq!(identical.user.id, 1);
        assert!(identical.user.email.is_empty());
        let pins = [
            Scope::Pinned(Region::Cn, a.clone()),
            Scope::Pinned(Region::Cn, b.clone()),
        ];
        for scope in &pins {
            for op in [
                "list", "open", "load", "key", "backup", "schedule", "stop", "pin", "transfer",
                "validate", "verify", "drill", "archive",
            ] {
                assert!(scope.authorize(op, None, Some(&a), &identical).is_err());
                assert!(scope.authorize(op, None, Some(&b), &identical).is_err());
            }
            assert!(scope.authorize("extract", None, None, &identical).is_err());
        }
        assert_eq!(
            pins[0]
                .authorize("extract", None, Some(&a), &identical)
                .unwrap(),
            a
        );
        assert!(pins[0]
            .authorize("extract", None, Some(&b), &identical)
            .is_err());
        assert!(pins[1]
            .authorize("extract", None, Some(&a), &identical)
            .is_err());
        assert_eq!(
            pins[1]
                .authorize("extract", None, Some(&b), &identical)
                .unwrap(),
            b
        );
        assert!(Scope::Hosted
            .authorize("list", None, None, &identical)
            .is_err());
        assert!(Scope::Denied
            .authorize("list", Some(&a), None, &identical)
            .is_err());
    }
    #[test]
    fn self_host_namespace_is_bound_to_store_and_user() {
        let mut ws = openlark_core::hosted::workspace(None, "Kay".into(), "today".into());
        ws.user.email = "owner@example.org".into();
        let a = tempfile::NamedTempFile::new().unwrap();
        let b = tempfile::NamedTempFile::new().unwrap();
        let scope = |f: &tempfile::NamedTempFile| {
            Scope::Embedded(f.path().to_owned())
                .authorize("list", None, None, &ws)
                .unwrap()
        };
        assert_ne!(scope(&a), scope(&b));
        assert_eq!(scope(&a), scope(&a));
        let remote = |s: &str, snapshot: &WorkspaceSnapshot| {
            Scope::SelfHosted(s.into()).authorize("list", None, None, snapshot)
        };
        for url in [
            "",
            "http://example.com",
            "https://localhost:443",
            "https://[::1]",
            "https://127.0.0.1",
            "https://ol.zseven.cn/",
        ] {
            assert!(remote(url, &ws).is_err())
        }
        let initial = remote("https://first.example.org", &ws).unwrap();
        assert_ne!(initial, remote("https://second.example.org", &ws).unwrap());
        ws.user.id = 2;
        assert_ne!(initial, remote("https://first.example.org", &ws).unwrap());
    }
}
