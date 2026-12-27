//! The hosted service is deliberately distinct from the self-hosted /api/snapshot client.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use openlark_core::model::WorkspaceSnapshot;
use reqwest::{
    blocking::{Client, RequestBuilder, Response},
    Method,
};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Cn,
    Global,
}

impl Region {
    pub fn hosted(server: Option<&str>) -> Option<Self> {
        match server.map(|s| s.trim_end_matches('/')) {
            Some("https://ol.zseven.cn") => Some(Self::Cn),
            Some("https://ol.zseven.tech") => Some(Self::Global),
            None => Some(Self::preferred()),
            _ => None,
        }
    }
    pub fn origin(self) -> &'static str {
        match self {
            Self::Cn => "https://ol.zseven.cn",
            Self::Global => "https://ol.zseven.tech",
        }
    }
    pub fn issuer(self) -> &'static str {
        match self {
            Self::Cn => "https://sso.zseven.cn",
            Self::Global => "https://sso.zseven.tech",
        }
    }
    fn preferred() -> Self {
        #[cfg(target_os = "macos")]
        let locale = std::process::Command::new("defaults")
            .args(["read", "-g", "AppleLocale"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        #[cfg(not(target_os = "macos"))]
        let locale = None::<String>;
        let locale = locale
            .or_else(|| std::env::var("LANG").ok())
            .unwrap_or_default();
        if locale.is_empty() || locale.starts_with("zh") || locale.contains("_CN") {
            Self::Cn
        } else {
            Self::Global
        }
    }
    fn entry(self) -> Result<keyring::Entry> {
        keyring::Entry::new("dev.openlark.desktop.sso", self.issuer()).map_err(|_| Error::Keychain)
    }
    fn offline_entry(self) -> Result<keyring::Entry> {
        keyring::Entry::new("dev.openlark.offline.v1", self.issuer()).map_err(|_|Error::Keychain)
    }
    /// The pin must match this region's still-present device credential.
    pub(crate) fn pinned_account(self) -> Result<String> {
        let token=self.entry()?.get_password().map_err(|_|Error::Keychain)?;
        let binding=self.offline_entry()?.get_password().map_err(|_|Error::Keychain)?;
        Self::validate_binding(&token,&binding)
    }
    fn validate_binding(token:&str,binding:&str)->Result<String>{
        let (fingerprint,account)=binding.split_once('/').ok_or(Error::Keychain)?;
        if !valid_token(token) || fingerprint!=hex::encode(Sha256::digest(token.as_bytes())) || account.len()!=64 || !account.bytes().all(|c|c.is_ascii_hexdigit()) {
            return Err(Error::Keychain)
        }
        Ok(account.into())
    }
    pub fn forget(self) -> Result<()> {
        if let Ok(entry)=self.offline_entry(){let _=entry.delete_credential();}
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(Error::Keychain),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Auth,
    Network,
    Unavailable,
    Invalid,
    Canceled,
    Conflict,
    Full,
    TooLarge,
    File,
    Keychain,
    Browser,
    Denied,
    Timeout,
}
pub type Result<T> = std::result::Result<T, Error>;
impl Error {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Auth => "登录已失效，请重新登录",
            Self::Network => "连接失败，请检查网络后重试",
            Self::Unavailable => "服务暂时不可用，请稍后重试",
            Self::Invalid => "服务响应异常，请稍后重试",
            Self::Canceled => "已取消登录",
            Self::Conflict => "云端有新版本，请先导出副本再重新加载",
            Self::Full => "云空间已满，请先清理附件",
            Self::TooLarge => "工作区快照上限 64 MB，单个附件上限 20 MB",
            Self::File => "无法读写文件，请检查路径和权限",
            Self::Keychain => "无法访问系统凭据，请检查授权",
            Self::Browser => "无法打开系统浏览器",
            Self::Denied => "未授权此设备，请重新登录",
            Self::Timeout => "登录请求已过期，请重试",
        }
    }
}

pub fn open_issues() {
    let _ = browser("https://github.com/ZSeven-W/openlark/issues/new");
}

pub fn browser(url: &str) -> Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    let mut child = std::process::Command::new(program)
        .arg(url)
        .spawn()
        .map_err(|_| Error::Browser)?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn send(request: RequestBuilder) -> Result<Response> {
    let response = request.send().map_err(|_| Error::Network)?;
    match response.status().as_u16() {
        200..=299 => Ok(response),
        401 | 403 => Err(Error::Auth),
        409 => Err(Error::Conflict),
        413 => Err(Error::TooLarge),
        507 => Err(Error::Full),
        429 | 500..=599 => Err(Error::Unavailable),
        _ => Err(Error::Invalid),
    }
}
fn read<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    send(request)?.json().map_err(|_| Error::Invalid)
}
#[derive(Deserialize)]
struct Pairing {
    pairing_id: String,
    verification_uri: String,
    poll_interval_seconds: u64,
}
#[derive(Deserialize)]
struct Decision {
    status: String,
}
#[derive(Deserialize)]
struct Grant {
    device_token: String,
}
#[derive(Deserialize)]
struct Profile {
    id: Uuid,
    username: String,
    display_name: Option<String>,
    primary_email: Option<String>,
    avatar_url: Option<String>,
}
fn valid_token(s: &str) -> bool {
    s.len() == 43
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn verify_link(region: Region, pairing: &Pairing) -> Result<()> {
    if !valid_token(&pairing.pairing_id)
        || pairing.verification_uri
            != format!(
                "{}/login?device_pairing={}",
                region.issuer(),
                pairing.pairing_id
            )
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

fn authorize(client: &Client, region: Region, cancel: &AtomicBool) -> Result<String> {
    let verifier = B64.encode(rand::random::<[u8; 32]>());
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    let api = format!("{}/api/v1/device/login", region.issuer());
    let os = std::env::consts::OS;
    let request = json!({"device_name":format!("OpenLark {os}"),"platform":format!("desktop_{os}"),
        "app_version":env!("CARGO_PKG_VERSION"), "challenge":challenge, "challenge_method":"S256"});
    let pairing: Pairing = read(client.post(format!("{api}/start")).json(&request))?;
    verify_link(region, &pairing)?;
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Canceled);
    }
    browser(&pairing.verification_uri)?;
    let deadline = Instant::now() + Duration::from_secs(300);
    let id = pairing.pairing_id;
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_secs(
            pairing.poll_interval_seconds.clamp(3, 10),
        ));
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Canceled);
        }
        let poll: Decision = read(
            client
                .get(format!("{api}/poll"))
                .query(&[("pairing_id", &id)]),
        )?;
        match poll.status.as_str() {
            "pending" => continue,
            "approved" => (),
            "denied" => return Err(Error::Denied),
            _ => return Err(Error::Timeout),
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Canceled);
        }
        let grant: Grant = read(
            client
                .post(format!("{api}/exchange"))
                .json(&json!({"pairing_id":id,"verifier":verifier})),
        )?;
        if !valid_token(&grant.device_token) {
            return Err(Error::Invalid);
        }
        return Ok(grant.device_token);
    }
    Err(Error::Timeout)
}

#[derive(Deserialize)]
pub struct Usage {
    pub used: u64,
    pub limit: u64,
}
#[derive(Deserialize)]
pub struct Saved {
    pub revision: u64,
    #[serde(flatten)]
    pub usage: Usage,
}
#[derive(Deserialize)]
pub struct Loaded {
    #[serde(flatten)]
    pub saved: Saved,
    pub snapshot: Option<WorkspaceSnapshot>,
}
#[derive(Deserialize, Clone, PartialEq, Eq)]
pub struct File {
    pub id: Uuid,
    pub name: String,
    pub size: u64,
}

// No Debug or Serialize: the bearer belongs only in the credential store and HTTPS headers.
pub struct Session {
    client: Client,
    region: Region,
    token: String,
    pub account: String,
    pub name: String,
    pub email: String,
    avatar_url: Option<String>,
}

impl Session {
    pub fn connect(
        region: Region,
        interactive: bool,
        cancel: &AtomicBool,
    ) -> Result<Option<(Self, Loaded)>> {
        let client = Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("OpenLark/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| Error::Invalid)?;
        let token = if interactive {
            authorize(&client, region, cancel)?
        } else {
            match region.entry()?.get_password() {
                Ok(token) if valid_token(&token) => token,
                Err(keyring::Error::NoEntry) => return Ok(None),
                Ok(_) => return Err(Error::Auth),
                Err(_) => return Err(Error::Keychain),
            }
        };
        let profile: Profile = read(
            client
                .get(format!("{}/api/v1/account", region.issuer()))
                .bearer_auth(&token),
        )?;
        if profile.id.is_nil() {
            return Err(Error::Auth);
        }
        let session = Self {
            client,
            region,
            token,
            account: hex::encode(Sha256::digest(format!("openlark-web/v1/{}", profile.id))),
            name: profile
                .display_name
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(profile.username),
            email: profile.primary_email.unwrap_or_default(),
            avatar_url: profile.avatar_url,
        };
        if interactive {
            if cancel.load(Ordering::Acquire) {
                let _ = session.revoke();
                return Err(Error::Canceled);
            }
            if region.entry()?.set_password(&session.token).is_err() {
                let _ = session.revoke();
                return Err(Error::Keychain);
            }
        }
        let loaded = session.load()?;
        Ok(Some((session, loaded)))
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("{}/api/cloud/{path}", self.region.origin()))
            .bearer_auth(&self.token)
            .header("X-OpenLark-Client", "desktop")
            .header("X-OpenLark-Account", &self.account)
    }
    // Fetch profile images without any bearer, cookies or redirects. Decode a
    // bounded thumbnail before giving the bytes to the GPU renderer.
    pub fn photo(&self) -> Option<(u64, std::sync::Arc<[u8]>)> {
        let url = reqwest::Url::parse(self.avatar_url.as_ref()?).ok()?;
        if url.scheme() != "https"
            || url.domain().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return None;
        }
        let response = self
            .client
            .get(url)
            .timeout(Duration::from_secs(5))
            .send()
            .ok()?;
        const MAX: u64 = 2 * 1024 * 1024;
        if response.status() != 200 || response.content_length().is_some_and(|n| n > MAX) {
            return None;
        }
        let mut bytes = Vec::new();
        response.take(MAX + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() > MAX as usize {
            return None;
        }
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(2048);
        limits.max_image_height = Some(2048);
        limits.max_alloc = Some(32 * 1024 * 1024);
        reader.limits(limits);
        let thumb = reader.decode().ok()?.thumbnail(128, 128);
        let mut out = std::io::Cursor::new(Vec::new());
        thumb.write_to(&mut out, image::ImageFormat::Png).ok()?;
        let bytes = out.into_inner();
        let key = u64::from_le_bytes(Sha256::digest(&bytes)[..8].try_into().ok()?);
        Some((key, bytes.into()))
    }
    pub fn load(&self) -> Result<Loaded> {
        let v: Loaded = read(self.request(Method::GET, "snapshot"))?;
        if (v.saved.revision == 0) != v.snapshot.is_none() {
            return Err(Error::Invalid);
        }
        Ok(v)
    }
    pub fn save(
        &self,
        revision: u64,
        snapshot: &WorkspaceSnapshot,
        base: &WorkspaceSnapshot,
    ) -> Result<Saved> {
        #[derive(serde::Serialize)]
        struct Save<'a> {
            revision: u64,
            snapshot: &'a WorkspaceSnapshot,
        }
        let request = if revision == 0 {
            self.request(Method::PUT, "snapshot")
                .json(&Save { revision, snapshot })
        } else {
            self.request(Method::PATCH, "snapshot").json(
                &openlark_core::cloud_changes::Delta::between(revision, base, snapshot),
            )
        };
        let result: Saved = read(request)?;
        if revision.checked_add(1) != Some(result.revision) {
            return Err(Error::Invalid);
        }
        Ok(result)
    }
    pub(crate) fn delivery_origin(&self) -> &'static str {
        self.region.origin()
    }
    pub fn links(&self, body: serde_json::Value) -> Result<String> {
        let response: serde_json::Value = read(self.request(Method::POST, "snapshot").json(&body))?;
        Ok(response.to_string())
    }
    pub fn feedback(&self, body: String) -> u16 {
        let Ok(request) = serde_json::from_str::<serde_json::Value>(&body) else {
            return 400;
        };
        let Ok(response) = self
            .request(Method::POST, "feedback")
            .timeout(Duration::from_secs(15))
            .json(&request)
            .send()
        else {
            return 0;
        };
        if response.status().as_u16() != 200 {
            return response.status().as_u16();
        }
        match response.json::<serde_json::Value>() {
            Ok(data) if data["id"] == request["id"] && data["id"].is_string() => 200,
            _ => 0,
        }
    }
    pub fn quota(&self) -> Result<Usage> {
        read(self.request(Method::GET, "quota"))
    }
    pub fn files(&self) -> Result<Vec<File>> {
        read(self.request(Method::GET, "files"))
    }
    pub fn upload(&self, path: &Path) -> Result<()> {
        let name = path
            .file_name()
            .and_then(|p| p.to_str())
            .ok_or(Error::File)?;
        let file = std::fs::File::open(path).map_err(|_| Error::File)?;
        const MAX: u64 = 20 * 1024 * 1024;
        let mut data = Vec::new();
        file.take(MAX + 1)
            .read_to_end(&mut data)
            .map_err(|_| Error::File)?;
        if data.is_empty() {
            return Err(Error::File);
        }
        if data.len() as u64 > MAX {
            return Err(Error::TooLarge);
        }
        send(
            self.request(Method::POST, "files")
                .header("X-OpenLark-Name", urlencoding::encode(name).as_ref())
                .timeout(Duration::from_secs(120))
                .body(data),
        )?;
        Ok(())
    }
    /// Upload a migration entry under its reviewed name, never as a path.
    pub fn upload_bytes(&self, name: &str, bytes: Vec<u8>) -> Result<File> {
        if bytes.is_empty() || bytes.len() > 20 * 1024 * 1024 {
            return Err(Error::TooLarge);
        }
        read(self.request(Method::POST, "files")
            .header("X-OpenLark-Name", urlencoding::encode(name).as_ref())
            .timeout(Duration::from_secs(120))
            .body(bytes))
    }
    pub(crate) fn enable_pins(&self) -> Result<()> {
        let digest=hex::encode(Sha256::digest(self.token.as_bytes()));
        self.region.offline_entry()?.set_password(&format!("{digest}/{}",self.account)).map_err(|_|Error::Keychain)
    }
    pub fn attachment(&self, id: Uuid) -> Result<Vec<u8>> {
        let bytes = send(
            self.request(Method::GET, &format!("files/{id}"))
                .timeout(Duration::from_secs(120)),
        )?
        .bytes()
        .map_err(|_| Error::Network)?;
        if bytes.len() > 20 * 1024 * 1024 {
            return Err(Error::TooLarge);
        }
        Ok(bytes.to_vec())
    }
    pub fn download(&self, id: Uuid, path: &Path) -> Result<()> {
        std::fs::write(path, self.attachment(id)?).map_err(|_| Error::File)
    }
    pub fn remove(&self, id: Uuid) -> Result<()> {
        send(self.request(Method::DELETE, &format!("files/{id}")))?;
        Ok(())
    }
    fn revoke(&self) -> Result<()> {
        match send(
            self.client
                .post(format!("{}/api/v1/auth/logout", self.region.issuer()))
                .bearer_auth(&self.token)
                .json(&json!({})),
        ) {
            Ok(_) | Err(Error::Auth) => Ok(()),
            Err(e) => Err(e),
        }
    }
    pub fn logout(&self) -> Result<()> {
        self.revoke()?;
        self.region.forget()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_requires_matching_device_and_account_material() {
        let token = "a".repeat(43);
        let account = "c".repeat(64);
        let digest = hex::encode(Sha256::digest(token.as_bytes()));
        let claim=format!("{digest}/{account}");
        assert_eq!(Region::validate_binding(&token,&claim).unwrap(),account);
        for (t,b) in [("",claim.clone()),(&"d".repeat(43),claim.clone()),(&token,String::new()),(&token,format!("{digest}/../bad"))] {
            assert_eq!(Region::validate_binding(t,&b),Err(Error::Keychain));
        }
    }
    #[test]
    fn hosted_server_and_browser_links_are_exactly_scoped() {
        assert!(Region::hosted(None).is_some());
        assert_eq!(
            Region::hosted(Some("https://ol.zseven.tech/")),
            Some(Region::Global)
        );
        assert_eq!(Region::hosted(Some("http://127.0.0.1:8080")), None);
        let id = "A".repeat(43);
        let mut pairing = Pairing {
            pairing_id: id.clone(),
            verification_uri: format!("https://sso.zseven.cn/login?device_pairing={id}"),
            poll_interval_seconds: 3,
        };
        assert!(verify_link(Region::Cn, &pairing).is_ok());
        assert!(verify_link(Region::Global, &pairing).is_err());
        pairing.verification_uri.push_str("&next=other");
        assert!(verify_link(Region::Cn, &pairing).is_err());
    }
    #[test]
    fn web_and_desktop_share_empty_workspace_and_revision_format() {
        let loaded: Loaded = serde_json::from_value(
            json!({"revision":0,"snapshot":null,"limit":1073741824,"used":10}),
        )
        .unwrap();
        let snapshot =
            openlark_core::hosted::workspace(loaded.snapshot, "测试".into(), "now".into());
        assert!(snapshot.docs.is_empty() && snapshot.collaborators.is_empty());
        assert_eq!(snapshot.user.name, "测试");
        assert_eq!(loaded.saved.usage.used, 10);
    }
}
