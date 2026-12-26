//! Private product feedback. No workspace data is copied into the inbox.
use super::*;
use uuid::Uuid;

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Report {
    id: String,
    category: String,
    message: String,
    platform: String,
    version: String,
}

fn parse(body: &[u8]) -> Result<(Uuid, Report)> {
    let mut report: Report = serde_json::from_slice(body).map_err(|_| Error::BadInput)?;
    let id = Uuid::parse_str(&report.id).map_err(|_| Error::BadInput)?;
    report.message = report.message.trim().to_owned();
    if id.is_nil()
        || !matches!(report.category.as_str(), "bug" | "idea" | "rant")
        || !matches!(
            report.platform.as_str(),
            "web" | "macos" | "windows" | "linux"
        )
        || report.version.is_empty()
        || report.version.len() > 32
        || !report
            .version
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-+".contains(&c))
        || report.message.is_empty()
        || report.message.chars().count() > 2000
        || report
            .message
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(Error::BadInput);
    }
    Ok((id, report))
}

fn label(space: &[u8], id: Uuid) -> String {
    format!("feedback/{}/{id}", hex::encode(space))
}

pub async fn submit(
    State(a): State<Arc<Storage>>,
    h: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>> {
    let space = identity(&a.ticket_key, &h)?;
    let (id, report) = parse(&body)?;
    let clear = serde_json::to_vec(&report).map_err(|_| Error::Data)?;
    let context = label(&space, id);
    let sealed = a.vault.seal(&context, &clear)?;
    if let Some(old) = a.db.insert_report(space, *id.as_bytes(), sealed).await? {
        if a.vault.open(&context, &old)? != clear {
            return Err(Error::Conflict);
        }
    }
    Ok(Json(json!({"id":report.id})))
}

// Local operator command only. JSON escaping also keeps control sequences out of terminals.
pub async fn inbox(db: db::Db, vault: vault::Vault, limit: u32) -> Result<()> {
    if !(1..=500).contains(&limit) {
        return Err(Error::BadInput);
    }
    for (space, id, time, body) in db.reports(limit).await? {
        let id = Uuid::from_slice(&id).map_err(|_| Error::Data)?;
        let clear = vault.open(&label(&space, id), &body)?;
        let entry: Report = serde_json::from_slice(&clear).map_err(|_| Error::Data)?;
        println!("{}", json!({"created_at":time,"report":entry}));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input() -> Value {
        json!({"id":Uuid::new_v4().to_string(),"category":"rant","message":"  换行\n🧋  ","platform":"web","version":"0.5.2"})
    }

    #[test]
    fn only_explicit_feedback_fields() {
        let mut value = input();
        assert_eq!(
            parse(value.to_string().as_bytes()).unwrap().1.message,
            "换行\n🧋"
        );
        value["message"] = json!("字".repeat(2000));
        assert!(parse(value.to_string().as_bytes()).is_ok());
        for (key, bad) in [
            ("message", " \n ".into()),
            ("message", "🧋".repeat(2001)),
            ("category", "other".into()),
            ("id", "bad".into()),
            ("version", "".into()),
            ("platform", "mobile".into()),
            ("snapshot", "secret".into()),
        ] {
            let mut value = input();
            value[key] = Value::String(bad);
            assert!(matches!(
                parse(value.to_string().as_bytes()),
                Err(Error::BadInput)
            ));
        }
    }

    #[test]
    fn feedback_is_bound_to_account_and_request() {
        let v = vault::Vault::new(&[3; 32]).unwrap();
        let id = Uuid::new_v4();
        let cipher = v.seal(&label(&[5; 32], id), b"private").unwrap();
        assert!(v.open(&label(&[6; 32], id), &cipher).is_err());
        assert!(v.open(&label(&[5; 32], Uuid::new_v4()), &cipher).is_err());
        assert_eq!(v.open(&label(&[5; 32], id), &cipher).unwrap(), b"private");
    }
}
