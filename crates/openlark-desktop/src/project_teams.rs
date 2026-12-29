//! Only a server-issued offline lease can pin a shared note. The pin and its
//! draft are encrypted separately from all portable workspace data.
use crate::{
    cloud_api::{Error, Session},
    project_continuity::sealed,
};
use openlark_core::hub::{digest, now, teams::Preview};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{fs, io::Write, path::PathBuf, time::Duration};

type Answer = Result<Value, String>;
const UNAVAILABLE: &str = "共享权限已更改或过期 · Access changed or expired";
const LOCAL_ERR: &str = "无法读取离线草稿 · Cannot read the offline draft";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pin {
    account: String,
    id: String,
    generation: u64,
    preview: Preview,
    draft: Option<String>,
    issued: i64,
}

fn path(account: &str) -> Result<PathBuf, String> {
    let dir = std::env::home_dir()
        .ok_or(LOCAL_ERR)?
        .join(".openlark")
        .join("shared-notes");
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(&dir).map_err(|_| LOCAL_ERR)?;
    if dir.is_symlink() {
        return Err(LOCAL_ERR.into());
    }
    Ok(dir.join(format!("{}.sealed", digest(account))))
}

fn remove(account: &str) {
    if let Ok(p) = path(account) {
        let _ = fs::remove_file(p);
    }
}

impl Pin {
    fn valid(&self, account: &str, at: i64) -> bool {
        self.account == account
            && self.issued <= at
            && at < self.preview.expires.min(self.preview.offline_until)
    }
    fn save(&self) -> Result<(), String> {
        if !self.valid(&self.account, now()) {
            return Err(UNAVAILABLE.into());
        }
        let p = path(&self.account)?;
        let key = sealed::stored(&digest(&format!("team/{}", self.account)), true)?;
        let mut raw = tempfile::tempfile().map_err(|_| LOCAL_ERR)?;
        serde_json::to_writer(&mut raw, self).map_err(|_| LOCAL_ERR)?;
        raw.flush().map_err(|_| LOCAL_ERR)?;
        let mut temp =
            tempfile::NamedTempFile::new_in(p.parent().ok_or(LOCAL_ERR)?).map_err(|_| LOCAL_ERR)?;
        sealed::encrypt(&mut raw, temp.as_file_mut(), &key)?;
        temp.persist(&p).map_err(|_| LOCAL_ERR)?;
        Ok(())
    }
    fn load(account: &str) -> Result<Self, String> {
        let p = path(account)?;
        if p.is_symlink() || !p.is_file() || p.metadata().map_err(|_| LOCAL_ERR)?.len() > 2_000_000
        {
            return Err(LOCAL_ERR.into());
        }
        let key = sealed::stored(&digest(&format!("team/{account}")), false)?;
        let mut raw = fs::File::open(p).map_err(|_| LOCAL_ERR)?;
        let opened = sealed::open(&mut raw, &key)?;
        let pin: Self = serde_json::from_reader(opened).map_err(|_| LOCAL_ERR)?;
        if !pin.valid(account, now()) {
            remove(account);
            return Err(UNAVAILABLE.into());
        }
        Ok(pin)
    }
}

fn update_pin(s: &Session, op: &str, data: &Value) -> Answer {
    let account = &s.account;
    if op == "forget" {
        remove(account);
        return Ok(json!({"forgotten":true}));
    }
    let mut pin = Pin::load(account)?;
    if op == "draft" {
        let body = data["body"].as_str().ok_or(LOCAL_ERR)?;
        if !pin.preview.role.can_edit()
            || body.len() > 128 * 1024
            || data["id"] != pin.id
            || data["generation"] != pin.generation
            || data["doc"] != pin.preview.doc
            || data["revision"] != pin.preview.revision
        {
            return Err(UNAVAILABLE.into());
        }
        pin.draft = Some(body.into());
        pin.save()?;
        return Ok(json!({"draftSaved":true}));
    }
    let read = json!({"op":"read","id":pin.id,"generation":pin.generation,"doc":pin.preview.doc});
    let offline = match s.links(json!({"action":"teams","request":read})) {
        Ok(value) => {
            let fresh: Value = serde_json::from_str(&value).map_err(|_| LOCAL_ERR)?;
            let doc: Preview =
                serde_json::from_value(fresh["preview"].clone()).map_err(|_| LOCAL_ERR)?;
            if doc.offline_until <= now() || doc.doc != pin.preview.doc {
                remove(account);
                return Err(UNAVAILABLE.into());
            }
            if doc.revision != pin.preview.revision || doc.text != pin.preview.text {
                // A stale local change may be reviewed but never overwrites a newer edit.
                return Ok(
                    json!({"id":pin.id,"generation":pin.generation,"preview":doc,"staleDraft":pin.draft}),
                );
            }
            pin.preview = doc;
            false
        }
        Err(Error::Network | Error::Timeout) => true,
        Err(Error::Auth | Error::Denied | Error::Conflict | Error::Invalid) => {
            remove(account);
            return Err(UNAVAILABLE.into());
        }
        Err(e) => return Err(e.message().to_owned()),
    };
    if !pin.valid(account, now()) {
        return Err(UNAVAILABLE.into());
    }
    Ok(
        json!({"id":pin.id,"generation":pin.generation,"preview":pin.preview,"draft":pin.draft,"offline":offline}),
    )
}

fn self_hosted(mut data: Value) -> Answer {
    let config = data
        .as_object_mut()
        .and_then(|d| d.remove("selfHosted"))
        .ok_or("请先登录云空间")?;
    let origin = reqwest::Url::parse(config["origin"].as_str().ok_or(UNAVAILABLE)?)
        .map_err(|_| UNAVAILABLE)?;
    if !origin.username().is_empty()
        || origin.password().is_some()
        || origin.query().is_some()
        || origin.fragment().is_some()
        || origin.path() != "/"
        || !(origin.scheme() == "https"
            || (origin.scheme() == "http"
                && origin
                    .host_str()
                    .and_then(|h| h.trim_matches(['[', ']']).parse::<std::net::IpAddr>().ok())
                    .is_some_and(|ip| ip.is_loopback())))
    {
        return Err("请选择 HTTPS 地址或本机回环地址".into());
    }
    let token = config["token"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(UNAVAILABLE)?;
    let url = origin.join("/api/teams").map_err(|_| UNAVAILABLE)?;
    let http = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| UNAVAILABLE)?;
    http.post(url)
        .bearer_auth(token)
        .json(&data)
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json())
        .map_err(|_| UNAVAILABLE.into())
}

pub fn handle(action: &str, mut data: Value, session: Option<&Session>) -> Answer {
    if action != "command" {
        return Err(UNAVAILABLE.into());
    }
    let Some(s) = session else {
        return self_hosted(data);
    };
    if data.get("selfHosted").is_some() {
        return Err(UNAVAILABLE.into());
    }
    let op = data["op"].as_str().ok_or(UNAVAILABLE)?.to_owned();
    if op == "copy" {
        if data["account"] != s.account {
            return Err(UNAVAILABLE.into());
        }
        arboard::Clipboard::new()
            .and_then(|mut c| c.set_text(s.account.clone()))
            .map_err(|_| "复制失败")?;
        return Ok(json!({"copied":true}));
    }
    if matches!(op.as_str(), "resume" | "draft" | "forget") {
        return update_pin(s, &op, &data);
    }
    if op == "pin" {
        data["op"] = json!("read")
    }
    let response = s
        .links(json!({"action":"teams","request":data}))
        .map_err(|err| {
            if matches!(
                err,
                Error::Auth | Error::Denied | Error::Conflict | Error::Invalid
            ) && data.get("id").is_some()
            {
                if let Ok(pin) = Pin::load(&s.account) {
                    if data["id"] == pin.id
                        && data["generation"] == pin.generation
                        && matches!(err, Error::Auth | Error::Denied | Error::Invalid)
                    {
                        remove(&s.account);
                    }
                }
            }
            err.message().to_owned()
        })?;
    let value: Value = serde_json::from_str(&response).map_err(|_| UNAVAILABLE)?;
    if op == "pin" {
        let pin = Pin {
            account: s.account.clone(),
            id: data["id"].as_str().ok_or(UNAVAILABLE)?.into(),
            generation: data["generation"].as_u64().ok_or(UNAVAILABLE)?,
            preview: serde_json::from_value(value["preview"].clone()).map_err(|_| UNAVAILABLE)?,
            draft: None,
            issued: now(),
        };
        pin.save()?;
        return Ok(json!({"pinned":true}));
    }
    if let Some(list) = value["memberships"].as_array() {
        if path(&s.account).is_ok_and(|p| p.is_file()) {
            if let Ok(pin) = Pin::load(&s.account) {
                if !list.iter().any(|r| {
                    r["id"] == pin.id && r["generation"] == pin.generation && r["accepted"] == true
                }) {
                    remove(&s.account)
                }
            }
        }
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_local_copy_needs_its_own_live_lease_and_the_same_account() {
        let mut pin = Pin {
            account: "account-a".into(),
            id: "membership-id".into(),
            generation: 5,
            issued: 30,
            preview: Preview {
                doc: 35,
                title: "Title".into(),
                text: "Test".into(),
                comments: Vec::new(),
                revision: 7,
                review: String::new(),
                draft: None,
                role: openlark_core::hub::teams::Role::Read,
                expires: 180,
                offline_until: 0,
            },
            draft: None,
        };
        assert!(!pin.valid("account-a", 40));
        pin.preview.offline_until = 110;
        assert!(pin.valid("account-a", 40));
        assert!(!pin.valid("account-b", 40));
        assert!(!pin.valid("account-a", 20));
        assert!(!pin.valid("account-a", 110));
        pin.preview.expires = 50;
        assert!(!pin.valid("account-a", 50));
    }
}
