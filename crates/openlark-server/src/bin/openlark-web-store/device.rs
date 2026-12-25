//! Loopback verifier for native ZSeven device sessions. No browser cookies,
//! database or OSS credentials. Only a short-lived ticket reaches the store.
use super::*;
use sha2::Digest;
use std::time::Duration;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeviceConfig {
    listen: SocketAddr,
    issuer: String,
    ticket_key: String,
}

#[derive(Deserialize)]
struct Profile {
    id: Uuid,
}

struct Verifier {
    client: reqwest::Client,
    account_url: String,
    key: Space,
}

fn one<'a>(h: &'a HeaderMap, name: &'static str) -> Result<&'a str> {
    let mut values = h.get_all(name).iter();
    let value = values
        .next()
        .and_then(|v| v.to_str().ok())
        .ok_or(Error::Unauthorized)?;
    if values.next().is_some() {
        return Err(Error::Unauthorized);
    }
    Ok(value)
}

fn credentials(h: &HeaderMap) -> Result<(&str, Space)> {
    if one(h, "x-openlark-client")? != "desktop"
        || h.contains_key("origin")
        || h.contains_key("sec-fetch-site")
        || h.contains_key("cookie")
    {
        return Err(Error::Unauthorized);
    }
    let token = one(h, "authorization")?
        .strip_prefix("Bearer ")
        .ok_or(Error::Unauthorized)?;
    if token.len() != 43
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(Error::Unauthorized);
    }
    let space = secret(one(h, "x-openlark-account")?).map_err(|_| Error::Unauthorized)?;
    Ok((token, space))
}

async fn verify(State(v): State<Arc<Verifier>>, h: HeaderMap) -> Result<Response> {
    let (token, space) = credentials(&h)?;
    let mut response = v
        .client
        .get(&v.account_url)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|_| Error::Storage)?;
    match response.status().as_u16() {
        200 => (),
        401 | 403 => return Err(Error::Unauthorized),
        _ => return Err(Error::Storage),
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Error::Storage)? {
        if data.len() + chunk.len() > 65536 {
            return Err(Error::Storage);
        }
        data.extend_from_slice(&chunk);
    }
    let Profile { id } = serde_json::from_slice(&data).map_err(|_| Error::Storage)?;
    let verified: Space = Sha256::digest(format!("openlark-web/v1/{id}")).into();
    if id.is_nil() || verified != space {
        return Err(Error::Unauthorized);
    }
    Ok((
        [("x-openlark-ticket", ticket(&v.key, &verified))],
        StatusCode::NO_CONTENT,
    )
        .into_response())
}

pub async fn run(raw: &[u8]) -> Result<()> {
    let cfg: DeviceConfig = serde_json::from_slice(raw).map_err(|_| Error::Config)?;
    let issuer = reqwest::Url::parse(&cfg.issuer).map_err(|_| Error::Config)?;
    if issuer.scheme() != "https" || issuer.origin().ascii_serialization() != cfg.issuer {
        return Err(Error::Config);
    }
    let v = Verifier {
        account_url: format!("{}/api/v1/account", cfg.issuer),
        key: secret(&cfg.ticket_key)?,
        client: reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| Error::Config)?,
    };
    serve(
        cfg.listen,
        Router::new()
            .route("/readyz", get(|| async { "ready" }))
            .route("/verify", get(verify))
            .with_state(Arc::new(v)),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn account_is_derived_from_sso_and_never_from_the_requested_header() {
        let id = Uuid::new_v4();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/api/v1/account", listener.local_addr().unwrap());
        let app = Router::new().route(
            "/api/v1/account",
            get(move |headers: HeaderMap| async move {
                assert!(headers.get("cookie").is_none());
                if headers["authorization"] != format!("Bearer {}", "x".repeat(43)) {
                    return StatusCode::UNAUTHORIZED.into_response();
                }
                Json(json!({"id":id})).into_response()
            }),
        );
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = State(Arc::new(Verifier {
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            account_url: url,
            key: [3; 32],
        }));
        let mut h = HeaderMap::new();
        h.insert("x-openlark-client", "desktop".parse().unwrap());
        h.insert(
            "authorization",
            format!("Bearer {}", "x".repeat(43)).parse().unwrap(),
        );
        h.insert("x-openlark-account", "0".repeat(64).parse().unwrap());
        assert!(matches!(
            verify(state.clone(), h.clone()).await,
            Err(Error::Unauthorized)
        ));
        let space: Space = Sha256::digest(format!("openlark-web/v1/{id}")).into();
        h.insert("x-openlark-account", hex::encode(space).parse().unwrap());
        let response = verify(state.clone(), h.clone()).await.unwrap();
        assert_eq!(identity(&state.0.key, response.headers()).unwrap(), space);
        for key in ["cookie", "origin", "sec-fetch-site", "authorization"] {
            let mut invalid = h.clone();
            invalid.append(key, "invalid".parse().unwrap());
            assert!(credentials(&invalid).is_err());
        }
        h.insert(
            "authorization",
            format!("Bearer {}", "y".repeat(43)).parse().unwrap(),
        );
        assert!(matches!(verify(state, h).await, Err(Error::Unauthorized)));
        task.abort();
    }
}
