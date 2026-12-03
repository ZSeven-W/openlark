use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderName, HeaderValue, Request};
use axum::middleware::Next;
use axum::response::Response;
use base64::engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64_URL};
use base64::Engine;
use hmac::{Hmac, Mac};
use openlark_core::model::DlpCheckResult;
use rand::RngCore;
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub const DEFAULT_PBKDF2_ITERATIONS: u32 = 100_000;
const DUMMY_PBKDF2_HASH: &str =
    "pbkdf2$sha256$100000$00000000000000000000000000000000$0000000000000000000000000000000000000000000000000000000000000000";

type HmacSha256 = Hmac<Sha256>;

// ---------------------------------------------------------------------------
// Constant-time comparison, hashing, tokens, PBKDF2-HMAC-SHA256
// ---------------------------------------------------------------------------

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn hmac_sha256_hex(secret: &[u8], payload: &[u8]) -> String {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret).expect("HMAC takes any key length");
    mac.update(payload);
    hex::encode(mac.finalize().into_bytes())
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut buf = [0u8; N];
    rand::rng().fill_bytes(&mut buf);
    buf
}

pub fn new_session_token() -> (String, String) {
    let raw = random_bytes::<32>();
    let token = hex::encode(raw);
    let hash = sha256_hex(token.as_bytes());
    (token, hash)
}

pub fn new_pat_token() -> (String, String, String) {
    let raw = random_bytes::<24>();
    let body = B64_URL.encode(raw);
    let token = format!("ol_pat_{body}");
    let prefix: String = token.chars().take(15).collect();
    let hash = sha256_hex(token.as_bytes());
    (token, prefix, hash)
}

pub fn new_mfa_challenge_token() -> (String, String) {
    let raw = random_bytes::<24>();
    let token = format!("mfa_{}", hex::encode(raw));
    let hash = sha256_hex(token.as_bytes());
    (token, hash)
}

fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32, dk_len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(dk_len);
    let mut block_index = 1u32;
    while out.len() < dk_len {
        let mut mac =
            <HmacSha256 as Mac>::new_from_slice(password).expect("HMAC accepts any key size");
        mac.update(salt);
        mac.update(&block_index.to_be_bytes());
        let mut u = mac.finalize().into_bytes();
        let mut t = u;
        for _ in 1..iterations {
            let mut m =
                <HmacSha256 as Mac>::new_from_slice(password).expect("HMAC accepts any key size");
            m.update(&u);
            u = m.finalize().into_bytes();
            for (dst, src) in t.iter_mut().zip(u.iter()) {
                *dst ^= *src;
            }
        }
        let take = (dk_len - out.len()).min(t.len());
        out.extend_from_slice(&t[..take]);
        block_index += 1;
    }
    out
}

/// Hash a password using PBKDF2-HMAC-SHA256 with a 16-byte random salt.
pub fn hash_password(password: &str, iterations: u32) -> Result<String, String> {
    let iters = iterations.clamp(10_000, 1_000_000);
    let salt = random_bytes::<16>();
    let dk = pbkdf2_hmac_sha256(password.as_bytes(), &salt, iters, 32);
    Ok(format!(
        "pbkdf2$sha256${iters}${}${}",
        hex::encode(salt),
        hex::encode(dk)
    ))
}

/// Verify a password against a stored PBKDF2-HMAC-SHA256 hash in constant time.
pub fn verify_password(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() != 5 || parts[0] != "pbkdf2" || parts[1] != "sha256" {
        return false;
    }
    let Ok(iters) = parts[2].parse::<u32>() else {
        return false;
    };
    if iters == 0 || iters > 2_000_000 {
        return false;
    }
    let Ok(salt) = hex::decode(parts[3]) else {
        return false;
    };
    let Ok(expected) = hex::decode(parts[4]) else {
        return false;
    };
    if expected.is_empty() {
        return false;
    }
    let actual = pbkdf2_hmac_sha256(password.as_bytes(), &salt, iters, expected.len());
    constant_time_eq(&actual, &expected)
}

/// Verify password without leaking whether an email exists (never skips PBKDF2 work).
pub fn verify_password_constant_time(password: &str, stored: Option<&str>) -> bool {
    match stored {
        Some(h) => verify_password(password, h),
        None => {
            let _ = verify_password(password, DUMMY_PBKDF2_HASH);
            false
        }
    }
}

// ---------------------------------------------------------------------------
// AES-256-GCM Secret Sealing
// ---------------------------------------------------------------------------

pub fn derive_server_key(env_secret: Option<&str>, fallback_seed: Option<&str>) -> [u8; 32] {
    let mut hasher = Sha256::new();
    match env_secret.filter(|s| !s.trim().is_empty()) {
        Some(s) => {
            hasher.update(b"openlark-secret-v1:");
            hasher.update(s.as_bytes());
        }
        None => {
            hasher.update(b"openlark-local-ephemeral-v1:");
            if let Some(seed) = fallback_seed {
                hasher.update(seed.as_bytes());
            } else {
                hasher.update(random_bytes::<32>());
            }
        }
    }
    let digest = hasher.finalize();
    let mut key = [0u8; 32];
    key.copy_from_slice(&digest);
    key
}

pub fn seal_secret(key: &[u8; 32], plaintext: &[u8]) -> Result<String, String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| e.to_string())?;
    let nonce_bytes = random_bytes::<12>();
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|e| format!("aes-gcm encrypt failed: {e}"))?;
    let mut combined = Vec::with_capacity(12 + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);
    Ok(format!("v1:{}", B64_STD.encode(combined)))
}

pub fn unseal_secret(key: &[u8; 32], sealed: &str) -> Result<Vec<u8>, String> {
    let b64 = sealed
        .strip_prefix("v1:")
        .ok_or_else(|| "unsupported sealed secret version".to_string())?;
    let combined = B64_STD
        .decode(b64)
        .map_err(|e| format!("invalid sealed base64: {e}"))?;
    if combined.len() < 13 {
        return Err("sealed payload too short".into());
    }
    let (nonce_bytes, ct) = combined.split_at(12);
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| e.to_string())?;
    cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ct)
        .map_err(|e| format!("aes-gcm decrypt failed: {e}"))
}

// ---------------------------------------------------------------------------
// RFC 6238 TOTP (HMAC-SHA1, 6 digits, 30s period, ±1 step skew)
// ---------------------------------------------------------------------------

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

pub fn base32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    let mut buffer = 0u32;
    let mut bits_left = 0u8;
    for &b in data {
        buffer = (buffer << 8) | (b as u32);
        bits_left += 8;
        while bits_left >= 5 {
            bits_left -= 5;
            let idx = ((buffer >> bits_left) & 0x1F) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
        }
    }
    if bits_left > 0 {
        let idx = ((buffer << (5 - bits_left)) & 0x1F) as usize;
        out.push(BASE32_ALPHABET[idx] as char);
    }
    out
}

pub fn base32_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut buffer = 0u32;
    let mut bits_left = 0u8;
    for ch in input.chars() {
        if ch == '=' || ch.is_whitespace() || ch == '-' {
            continue;
        }
        let upper = ch.to_ascii_uppercase();
        let val = match upper {
            'A'..='Z' => (upper as u8 - b'A') as u32,
            '2'..='7' => (upper as u8 - b'2' + 26) as u32,
            _ => return Err(format!("invalid base32 character '{ch}'")),
        };
        buffer = (buffer << 5) | val;
        bits_left += 5;
        if bits_left >= 8 {
            bits_left -= 8;
            out.push(((buffer >> bits_left) & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

fn hmac_sha1(key: &[u8], data: &[u8]) -> [u8; 20] {
    let mut k_pad = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha1_digest(key);
        k_pad[..20].copy_from_slice(&hashed);
    } else {
        k_pad[..key.len()].copy_from_slice(key);
    }

    let mut ipad = Vec::with_capacity(64 + data.len());
    let mut opad = Vec::with_capacity(64 + 20);
    for &b in &k_pad {
        ipad.push(b ^ 0x36);
        opad.push(b ^ 0x5c);
    }
    ipad.extend_from_slice(data);
    let inner = sha1_digest(&ipad);
    opad.extend_from_slice(&inner);
    sha1_digest(&opad)
}

pub fn generate_totp_secret() -> String {
    let raw = random_bytes::<20>();
    base32_encode(&raw)
}

pub fn hotp_code(secret: &[u8], counter: u64) -> String {
    let digest = hmac_sha1(secret, &counter.to_be_bytes());
    let offset = (digest[19] & 0x0F) as usize;
    let bin_code = (((digest[offset] & 0x7F) as u32) << 24)
        | ((digest[offset + 1] as u32) << 16)
        | ((digest[offset + 2] as u32) << 8)
        | (digest[offset + 3] as u32);
    format!("{:06}", bin_code % 1_000_000)
}

pub fn totp_code_at(secret_b32: &str, unix_secs: u64) -> Result<String, String> {
    let secret = base32_decode(secret_b32)?;
    Ok(hotp_code(&secret, unix_secs / 30))
}

pub fn verify_totp(secret_b32: &str, code: &str, unix_secs: u64) -> bool {
    let trimmed = code.trim();
    if trimmed.len() != 6 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let Ok(secret) = base32_decode(secret_b32) else {
        return false;
    };
    let step = unix_secs / 30;
    for delta in [-1i64, 0, 1] {
        let Some(candidate_step) = step.checked_add_signed(delta) else {
            continue;
        };
        let expected = hotp_code(&secret, candidate_step);
        if constant_time_eq(trimmed.as_bytes(), expected.as_bytes()) {
            return true;
        }
    }
    false
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn generate_recovery_codes(count: usize) -> Vec<String> {
    let mut codes = Vec::with_capacity(count);
    for _ in 0..count {
        let raw = random_bytes::<4>();
        let hex_code = hex::encode_upper(raw);
        codes.push(format!("{}-{}", &hex_code[0..4], &hex_code[4..8]));
    }
    codes
}

// ---------------------------------------------------------------------------
// Sliding-window Auth Rate Limiter
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct AuthRateLimiter {
    buckets: Arc<Mutex<HashMap<String, VecDeque<Instant>>>>,
}

impl Default for AuthRateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl AuthRateLimiter {
    pub fn new() -> Self {
        Self {
            buckets: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Returns `Ok(())` if under limit, or `Err(retry_after_seconds)` if exceeded.
    pub fn check_and_record(&self, key: &str, max_requests: usize, window: Duration) -> Result<(), u64> {
        if max_requests == 0 {
            return Ok(());
        }
        let now = Instant::now();
        let mut guard = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let q = guard.entry(key.to_string()).or_default();
        while let Some(&front) = q.front() {
            if now.duration_since(front) >= window {
                q.pop_front();
            } else {
                break;
            }
        }
        if q.len() >= max_requests {
            let oldest = *q.front().unwrap_or(&now);
            let wait = window
                .saturating_sub(now.duration_since(oldest))
                .as_secs()
                .max(1);
            return Err(wait);
        }
        q.push_back(now);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// DLP Rule Checker
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DlpRule {
    pub id: String,
    pub name: String,
    pub pattern: String,
    pub severity: String,
    pub is_regex: bool,
    pub enabled: bool,
}

pub fn default_dlp_rules() -> Vec<DlpRule> {
    vec![
        DlpRule {
            id: "aws_key".into(),
            name: "AWS Access Key".into(),
            pattern: r"AKIA[0-9A-Z]{16}".into(),
            severity: "high".into(),
            is_regex: true,
            enabled: true,
        },
        DlpRule {
            id: "private_key".into(),
            name: "Private Key Block".into(),
            pattern: r"-----BEGIN (?:RSA |EC |OPENSSH |DSA )?PRIVATE KEY-----".into(),
            severity: "critical".into(),
            is_regex: true,
            enabled: true,
        },
        DlpRule {
            id: "openlark_pat".into(),
            name: "OpenLark PAT Token".into(),
            pattern: r"ol_pat_[A-Za-z0-9_-]{16,}".into(),
            severity: "high".into(),
            is_regex: true,
            enabled: true,
        },
        DlpRule {
            id: "secret_keyword".into(),
            name: "Sensitive Keyword".into(),
            pattern: "secret-key".into(),
            severity: "high".into(),
            is_regex: false,
            enabled: true,
        },
        DlpRule {
            id: "confidential_cn".into(),
            name: "绝密级标记".into(),
            pattern: "绝密".into(),
            severity: "medium".into(),
            is_regex: false,
            enabled: true,
        },
    ]
}

pub fn validate_dlp_rule(rule: &DlpRule) -> Result<(), String> {
    if rule.pattern.trim().is_empty() {
        return Err("empty DLP pattern".into());
    }
    if rule.is_regex {
        RegexBuilder::new(&rule.pattern)
            .size_limit(1 << 20)
            .build()
            .map_err(|e| format!("invalid DLP regex '{}': {e}", rule.pattern))?;
    }
    Ok(())
}

pub fn check_dlp(text: &str, custom_rules: &[DlpRule]) -> DlpCheckResult {
    let mut rules = default_dlp_rules();
    rules.extend(custom_rules.iter().cloned());

    let mut matches = Vec::new();
    let mut highest = "none";
    let rank = |s: &str| match s {
        "critical" => 4,
        "high" => 3,
        "medium" => 2,
        "low" => 1,
        _ => 0,
    };

    for rule in rules {
        if !rule.enabled || rule.pattern.is_empty() {
            continue;
        }
        let matched = if rule.is_regex {
            match RegexBuilder::new(&rule.pattern).size_limit(1 << 20).build() {
                Ok(re) => re.find(text).map(|m| m.as_str().to_string()),
                Err(_) => None,
            }
        } else {
            text.find(&rule.pattern).map(|_| rule.pattern.clone())
        };
        if let Some(hit) = matched {
            if rank(&rule.severity) > rank(highest) {
                highest = match rule.severity.as_str() {
                    "critical" => "critical",
                    "high" => "high",
                    "medium" => "medium",
                    _ => "low",
                };
            }
            if !matches.contains(&hit) {
                matches.push(hit);
            }
        }
    }

    let blocked = !matches.is_empty();
    let count = matches.len();
    DlpCheckResult {
        allowed: !blocked,
        blocked,
        severity: highest.to_string(),
        matches,
        summary: if count == 0 {
            "no sensitive content detected".to_string()
        } else {
            format!("{count} sensitive match(es) detected")
        },
    }
}

// ---------------------------------------------------------------------------
// Observability / Prometheus Metrics & Security Headers Middleware
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct MetricsRegistry {
    pub requests_total: AtomicU64,
    pub requests_4xx: AtomicU64,
    pub requests_5xx: AtomicU64,
    pub latency_us_total: AtomicU64,
    pub ws_active_connections: AtomicU64,
    pub status_counts: Mutex<BTreeMap<u16, u64>>,
}

impl MetricsRegistry {
    pub fn record_http(&self, status: u16, elapsed: Duration) {
        self.requests_total.fetch_add(1, Ordering::Relaxed);
        if (400..500).contains(&status) {
            self.requests_4xx.fetch_add(1, Ordering::Relaxed);
        } else if status >= 500 {
            self.requests_5xx.fetch_add(1, Ordering::Relaxed);
        }
        self.latency_us_total
            .fetch_add(elapsed.as_micros() as u64, Ordering::Relaxed);
        if let Ok(mut map) = self.status_counts.lock() {
            *map.entry(status).or_insert(0) += 1;
        }
    }

    pub fn render_prometheus(&self, active_rooms: usize) -> String {
        let total = self.requests_total.load(Ordering::Relaxed);
        let r4 = self.requests_4xx.load(Ordering::Relaxed);
        let r5 = self.requests_5xx.load(Ordering::Relaxed);
        let lat_ms = (self.latency_us_total.load(Ordering::Relaxed) as f64) / 1000.0;
        let ws = self.ws_active_connections.load(Ordering::Relaxed);

        let mut out = String::new();
        out.push_str("# HELP openlark_http_requests_total Total HTTP requests handled\n");
        out.push_str("# TYPE openlark_http_requests_total counter\n");
        out.push_str(&format!("openlark_http_requests_total {total}\n"));
        out.push_str("# HELP openlark_http_requests_4xx_total Total 4xx HTTP responses\n");
        out.push_str("# TYPE openlark_http_requests_4xx_total counter\n");
        out.push_str(&format!("openlark_http_requests_4xx_total {r4}\n"));
        out.push_str("# HELP openlark_http_requests_5xx_total Total 5xx HTTP responses\n");
        out.push_str("# TYPE openlark_http_requests_5xx_total counter\n");
        out.push_str(&format!("openlark_http_requests_5xx_total {r5}\n"));
        out.push_str("# HELP openlark_http_latency_ms_total Cumulative HTTP latency in milliseconds\n");
        out.push_str("# TYPE openlark_http_latency_ms_total counter\n");
        out.push_str(&format!("openlark_http_latency_ms_total {lat_ms:.3}\n"));
        out.push_str("# HELP openlark_ws_connections_active Active WebSocket connections\n");
        out.push_str("# TYPE openlark_ws_connections_active gauge\n");
        out.push_str(&format!("openlark_ws_connections_active {ws}\n"));
        out.push_str("# HELP openlark_collab_rooms_active Active CRDT collaboration rooms\n");
        out.push_str("# TYPE openlark_collab_rooms_active gauge\n");
        out.push_str(&format!("openlark_collab_rooms_active {active_rooms}\n"));

        if let Ok(map) = self.status_counts.lock() {
            for (code, count) in map.iter() {
                out.push_str(&format!(
                    "openlark_http_responses_by_status{{status=\"{code}\"}} {count}\n"
                ));
            }
        }
        out
    }
}

pub async fn security_headers_middleware(
    State(metrics): State<Arc<MetricsRegistry>>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let req_id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty() && s.len() <= 128 && s.is_ascii())
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let started = Instant::now();
    let mut resp = next.run(req).await;
    metrics.record_http(resp.status().as_u16(), started.elapsed());

    let headers = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&req_id) {
        headers.insert(HeaderName::from_static("x-request-id"), v);
    }
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("DENY"),
    );
    headers.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pbkdf2_roundtrip_and_constant_time_unknown() {
        let hash = hash_password("MyS3curePassword!", 100_000).unwrap();
        assert!(verify_password("MyS3curePassword!", &hash));
        assert!(!verify_password("WrongPassword", &hash));
        assert!(!verify_password_constant_time("anything", None));
    }

    #[test]
    fn aes_gcm_seal_and_unseal_roundtrip() {
        let key = derive_server_key(Some("test-secret-key"), None);
        let sealed = seal_secret(&key, b"JBSWY3DPEHPK3PXP").unwrap();
        let plain = unseal_secret(&key, &sealed).unwrap();
        assert_eq!(plain, b"JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn totp_rfc4226_and_rfc6238_vectors() {
        // RFC 4226 Appendix D test vector (secret = "12345678901234567890")
        let secret = b"12345678901234567890";
        assert_eq!(hotp_code(secret, 0), "755224");
        assert_eq!(hotp_code(secret, 1), "287082");
        assert_eq!(hotp_code(secret, 2), "359152");

        let b32 = base32_encode(secret);
        let code = totp_code_at(&b32, 1_700_000_000).unwrap();
        assert!(verify_totp(&b32, &code, 1_700_000_000));
        assert!(verify_totp(&b32, &code, 1_700_000_000 + 30));
        assert!(!verify_totp(&b32, "000000", 1_700_000_000));
    }

    #[test]
    fn dlp_detects_regex_and_keywords() {
        let res = check_dlp("token AKIAIOSFODNN7EXAMPLE and secret-key", &[]);
        assert!(res.blocked);
        assert_eq!(res.severity, "high");
        assert_eq!(res.matches.len(), 2);
    }

    #[test]
    fn rate_limiter_enforces_sliding_window() {
        let limiter = AuthRateLimiter::new();
        let w = Duration::from_secs(60);
        assert!(limiter.check_and_record("ip:1.2.3.4", 2, w).is_ok());
        assert!(limiter.check_and_record("ip:1.2.3.4", 2, w).is_ok());
        assert!(limiter.check_and_record("ip:1.2.3.4", 2, w).is_err());
    }
}
