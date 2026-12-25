//! ZSeven first-party application SSO, using a dedicated client per region.
use super::*;
use axum::{
    extract::Query,
    http::header::{COOKIE, SET_COOKIE},
    response::Redirect,
    routing::post,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::Mutex, time::Duration};
use uuid::Uuid;

const SESSION: &str = "__Host-ol_session";
const PENDING: &str = "__Host-ol_pending";
const TTL: u64 = 8 * 60 * 60;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AuthConfig {
    listen: SocketAddr,
    origin: String,
    issuer: String,
    client_id: String,
    client_secret: String,
    ticket_key: String,
}
struct Auth {
    cfg: AuthConfig,
    client: reqwest::Client,
    key: Space,
    pending: Mutex<HashMap<String, Pending>>,
    sessions: Mutex<HashMap<String, Session>>,
}
struct Pending {
    until: u64,
    state: String,
    verifier: String,
}
#[derive(Clone)]
struct Session {
    until: u64,
    space: Space,
    name: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Callback {
    code: String,
    iss: String,
    state: String,
}
#[derive(Deserialize)]
struct Exchange {
    user: User,
}
#[derive(Deserialize)]
struct User {
    id: Uuid,
    username: String,
    display_name: Option<String>,
    roles: Vec<String>,
}

fn token() -> String {
    B64.encode(rand::random::<[u8; 32]>())
}
fn cookie(h: &HeaderMap, name: &str) -> Option<String> {
    let mut matches = h
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|v| v.trim().split_once('='))
        .filter(|(n, _)| *n == name);
    let (_, v) = matches.next()?;
    if v.len() != 43 || matches.next().is_some() {
        return None;
    }
    Some(v.to_owned())
}
fn set_cookie(res: &mut Response, name: &str, value: &str, seconds: u64) {
    let cookie =
        format!("{name}={value}; Max-Age={seconds}; Path=/; Secure; HttpOnly; SameSite=Lax");
    res.headers_mut()
        .append(SET_COOKIE, cookie.parse().expect("valid cookie"));
}
impl Auth {
    fn callback(&self) -> String {
        format!("{}/api/cloud/callback", self.cfg.origin)
    }

    fn current(&self, h: &HeaderMap) -> Result<Session> {
        if h.get("x-openlark-client").and_then(|v| v.to_str().ok()) != Some("web")
            || h.get("origin")
                .is_some_and(|v| v.as_bytes() != self.cfg.origin.as_bytes())
            || h.get("sec-fetch-site").is_some_and(|v| v != "same-origin")
        {
            return Err(Error::Unauthorized);
        }
        let id = cookie(h, SESSION).ok_or(Error::Unauthorized)?;
        self.sessions
            .lock()
            .map_err(|_| Error::Storage)?
            .get(&id)
            .filter(|s| s.until > now())
            .cloned()
            .ok_or(Error::Unauthorized)
    }

    async fn exchange(&self, params: Callback, h: &HeaderMap) -> Result<Session> {
        if params.iss != self.cfg.issuer
            || params.code.is_empty()
            || params.code.len() > 2048
            || !params.code.bytes().all(|c| c.is_ascii_graphic())
        {
            return Err(Error::Unauthorized);
        }
        let binding = cookie(h, PENDING).ok_or(Error::Unauthorized)?;
        let pending = self
            .pending
            .lock()
            .map_err(|_| Error::Storage)?
            .remove(&binding)
            .ok_or(Error::Unauthorized)?;
        if pending.until <= now() || params.state != pending.state {
            return Err(Error::Unauthorized);
        }
        let response = self
            .client
            .post(format!("{}/api/v1/sso/exchange", self.cfg.issuer))
            .basic_auth(&self.cfg.client_id, Some(&self.cfg.client_secret))
            .header("accept", "application/json")
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", &params.code),
                ("redirect_uri", &self.callback()),
                ("code_verifier", &pending.verifier),
            ])
            .send()
            .await
            .map_err(|_| Error::Storage)?;
        if response.status() != StatusCode::OK
            || !response
                .headers()
                .get("cache-control")
                .is_some_and(|v| v == "no-store")
            || !response
                .headers()
                .get("content-type")
                .is_some_and(|v| v == "application/json; charset=utf-8")
        {
            return Err(Error::Unauthorized);
        }
        let bytes = response.bytes().await.map_err(|_| Error::Storage)?;
        if bytes.len() > 65536 {
            return Err(Error::Unauthorized);
        }
        let user = serde_json::from_slice::<Exchange>(&bytes)
            .map_err(|_| Error::Unauthorized)?
            .user;
        if user.id.is_nil() || !user.roles.iter().any(|r| r == "user") {
            return Err(Error::Unauthorized);
        }
        let name = user
            .display_name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(user.username);
        // Both trusted ZSeven issuers share the canonical user UUID directory.
        let space = Sha256::digest(format!("openlark-web/v1/{}", user.id)).into();
        Ok(Session {
            space,
            name,
            until: now() + TTL,
        })
    }
}

async fn login(State(a): State<Arc<Auth>>) -> Result<Response> {
    let binding = token();
    let verifier = token();
    let state = token();
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = reqwest::Url::parse(&format!("{}/api/v1/sso/authorize", a.cfg.issuer))
        .map_err(|_| Error::Config)?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &a.cfg.client_id)
        .append_pair("redirect_uri", &a.callback())
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    let mut p = a.pending.lock().map_err(|_| Error::Storage)?;
    p.retain(|_, v| v.until > now());
    if p.len() >= 4096 {
        return Err(Error::Busy);
    }
    p.insert(
        binding.clone(),
        Pending {
            until: now() + 600,
            state,
            verifier,
        },
    );
    let mut res = Redirect::to(url.as_str()).into_response();
    set_cookie(&mut res, PENDING, &binding, 600);
    Ok(res)
}

async fn callback(
    State(a): State<Arc<Auth>>,
    h: HeaderMap,
    Query(params): Query<Callback>,
) -> Result<Response> {
    let session = a.exchange(params, &h).await;
    let mut res = Redirect::to("/?cloud=login-failed").into_response();
    if let Ok(session) = session {
        let mut sessions = a.sessions.lock().map_err(|_| Error::Storage)?;
        sessions.retain(|_, v| v.until > now());
        if sessions.len() >= 20000 {
            return Err(Error::Busy);
        }
        if let Some(old) = cookie(&h, SESSION) {
            sessions.remove(&old);
        }
        let id = token();
        sessions.insert(id.clone(), session);
        res = Redirect::to("/").into_response();
        set_cookie(&mut res, SESSION, &id, TTL);
    }
    set_cookie(&mut res, PENDING, "", 0);
    Ok(res)
}

async fn logout(State(a): State<Arc<Auth>>, h: HeaderMap) -> Result<Response> {
    a.current(&h)?;
    let id = cookie(&h, SESSION).ok_or(Error::Unauthorized)?;
    a.sessions.lock().map_err(|_| Error::Storage)?.remove(&id);
    let mut res = StatusCode::NO_CONTENT.into_response();
    set_cookie(&mut res, SESSION, "", 0);
    Ok(res)
}
// Checking whether there is a session is a public operation. Only the
// separate verifier may grant access to snapshots and files.
async fn session(State(a): State<Arc<Auth>>, h: HeaderMap) -> Result<Json<Value>> {
    match a.current(&h) {
        Ok(s) => Ok(Json(json!({"account":hex::encode(s.space),"name":s.name}))),
        Err(Error::Unauthorized) => Ok(Json(json!({"account":null}))),
        Err(e) => Err(e),
    }
}

async fn verify(State(a): State<Arc<Auth>>, h: HeaderMap) -> Result<Response> {
    let s = a.current(&h)?;
    // The previous tab must not be able to save after the browser switched accounts.
    if h.get("x-openlark-account").and_then(|v| v.to_str().ok())
        != Some(hex::encode(s.space).as_str())
    {
        return Err(Error::Unauthorized);
    }
    Ok((
        [("x-openlark-ticket", ticket(&a.key, &s.space))],
        StatusCode::NO_CONTENT,
    )
        .into_response())
}

pub async fn run(raw: &[u8]) -> Result<()> {
    let cfg: AuthConfig = serde_json::from_slice(raw).map_err(|_| Error::Config)?;
    for root in [&cfg.origin, &cfg.issuer] {
        let u = reqwest::Url::parse(root).map_err(|_| Error::Config)?;
        if u.scheme() != "https" || u.origin().ascii_serialization() != *root {
            return Err(Error::Config);
        }
    }
    if cfg.client_secret.len() < 32 || cfg.client_id.is_empty() {
        return Err(Error::Config);
    }
    let key = secret(&cfg.ticket_key)?;
    let listen = cfg.listen;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .https_only(true)
        .build()
        .map_err(|_| Error::Config)?;
    let auth = Arc::new(Auth {
        cfg,
        client,
        key,
        pending: Mutex::default(),
        sessions: Mutex::default(),
    });
    let app = Router::new()
        .route("/readyz", get(|| async { "ok" }))
        .route("/api/cloud/login", get(login))
        .route("/api/cloud/callback", get(callback))
        .route("/api/cloud/session", get(session))
        .route("/api/cloud/logout", post(logout))
        .route("/verify", get(verify))
        .with_state(auth);
    serve(listen, app).await
}
#[test]
fn reject_ambiguous_session() {
    let mut h = HeaderMap::new();
    let first = token();
    h.insert(COOKIE, format!("{SESSION}={first}").parse().unwrap());
    assert_eq!(cookie(&h, SESSION), Some(first));
    h.append(COOKIE, format!("{SESSION}={}", token()).parse().unwrap());
    assert!(cookie(&h, SESSION).is_none());
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::Form, http::header::LOCATION};

    fn response_cookie(res: &Response, key: &str) -> String {
        res.headers()
            .get_all(SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find(|value| value.starts_with(key))
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string()
    }

    #[tokio::test]
    async fn regional_exchange_binds_browser_and_workspace() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let issuer = format!("http://{address}");
        let auth = Arc::new(Auth {
            cfg: AuthConfig {
                listen: address,
                issuer: issuer.clone(),
                origin: "https://editor.example.org".into(),
                client_id: "openlark_web".into(),
                client_secret: token(),
                ticket_key: String::new(),
            },
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            key: rand::random(),
            pending: Mutex::default(),
            sessions: Mutex::default(),
        });
        let guest = session(State(auth.clone()), HeaderMap::new())
            .await
            .unwrap();
        assert!(guest.0["account"].is_null());
        assert!(verify(State(auth.clone()), HeaderMap::new()).await.is_err());
        let redirect = login(State(auth.clone())).await.unwrap();
        let url = reqwest::Url::parse(redirect.headers()[LOCATION].to_str().unwrap()).unwrap();
        let q: HashMap<String, String> = url.query_pairs().into_owned().collect();
        assert_eq!(q["redirect_uri"], auth.callback());
        let challenge = q["code_challenge"].clone();
        let expected_basic = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD
                .encode(format!("openlark_web:{}", auth.cfg.client_secret))
        );
        let endpoint = Router::new().route(
            "/api/v1/sso/exchange",
            post(
                move |headers: HeaderMap, Form(input): Form<HashMap<String, String>>| async move {
                    assert_eq!(headers["authorization"], expected_basic);
                    assert_eq!(
                        input["redirect_uri"],
                        "https://editor.example.org/api/cloud/callback"
                    );
                    assert_eq!(
                        B64.encode(Sha256::digest(input["code_verifier"].as_bytes())),
                        challenge
                    );
                    let user =
                        json!({"user":{"id":Uuid::new_v4(),"username":"sample","roles":["user"]}});
                    (
                        [
                            ("content-type", "application/json; charset=utf-8"),
                            ("cache-control", "no-store"),
                        ],
                        user.to_string(),
                    )
                },
            ),
        );
        let server = tokio::spawn(async move { axum::serve(listener, endpoint).await.unwrap() });
        let params = || Callback {
            code: "test-code".to_string(),
            iss: issuer.clone(),
            state: q["state"].clone(),
        };
        let mut h = HeaderMap::new();
        assert!(auth.exchange(params(), &h).await.is_err());
        h.insert(COOKIE, response_cookie(&redirect, PENDING).parse().unwrap());
        let wrong = Callback {
            iss: "https://untrusted.example.org".into(),
            ..params()
        };
        assert!(auth.exchange(wrong, &h).await.is_err());
        let res = callback(State(auth.clone()), h.clone(), Query(params()))
            .await
            .unwrap();
        assert_eq!(res.headers()[LOCATION], "/");
        assert!(auth.exchange(params(), &h).await.is_err());
        h.insert(COOKIE, response_cookie(&res, SESSION).parse().unwrap());
        h.insert("x-openlark-client", "web".parse().unwrap());
        h.insert("origin", "https://editor.example.org".parse().unwrap());
        let s = auth.current(&h).unwrap();
        assert!(verify(State(auth.clone()), h.clone()).await.is_err());
        h.insert("x-openlark-account", hex::encode(s.space).parse().unwrap());
        let checked = verify(State(auth.clone()), h.clone()).await.unwrap();
        assert_eq!(identity(&auth.key, checked.headers()).unwrap(), s.space);
        h.insert("origin", "https://other.example.org".parse().unwrap());
        assert!(auth.current(&h).is_err());
        h.remove("origin");
        logout(State(auth.clone()), h.clone()).await.unwrap();
        assert!(auth.current(&h).is_err());
        server.abort();
    }
}
