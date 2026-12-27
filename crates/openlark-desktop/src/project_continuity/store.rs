//! Backups contain only authenticated ciphertext. S3 credentials are read
//! from the process environment at transfer time, never persisted by the app.
use super::*;
use openlark_server::storage::{sign_s3_digest, S3Config};
use reqwest::{
    blocking::{Client, Response},
    Method, Url,
};
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Directory(PathBuf),
    S3 {
        endpoint: String,
        bucket: String,
        region: String,
    },
}

fn configuration() -> Result<S3Config> {
    let env = |suffix: &str| {
        std::env::var(format!("OPENLARK_BACKUP_S3_{suffix}"))
            .ok()
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| format!("Configure OPENLARK_BACKUP_S3_{suffix} first"))
    };
    let endpoint = env("ENDPOINT")?.trim_end_matches('/').to_owned();
    let url = Url::parse(&endpoint).map_err(|_| "Invalid S3 endpoint")?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Use a plain HTTPS S3 endpoint without credentials or path".into());
    }
    let bucket = env("BUCKET")?;
    if bucket.is_empty()
        || bucket.len() > 63
        || bucket.contains("..")
        || bucket == "."
        || !bucket
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-.".contains(&c))
    {
        return Err("Invalid bucket".into());
    }
    Ok(S3Config {
        endpoint,
        bucket,
        region: env("REGION")?,
        access_key: env("ACCESS_KEY")?,
        secret_key: env("SECRET_KEY")?,
    })
}
impl Target {
    pub fn from_env() -> Result<Self> {
        let c = configuration()?;
        Ok(Self::S3 {
            endpoint: c.endpoint,
            bucket: c.bucket,
            region: c.region,
        })
    }
    pub fn description(&self) -> String {
        match self {
            Self::Directory(dir) => dir.to_string_lossy().into_owned(),
            Self::S3 {
                endpoint, bucket, ..
            } => format!("{endpoint}/{bucket}"),
        }
    }
    fn path(&self, id: Uuid) -> Result<PathBuf> {
        let Self::Directory(dir) = self else {
            return Err("Local directory required".into());
        };
        if !dir.is_absolute() || !dir.is_dir() || dir.canonicalize().map_err(io_error)? != *dir {
            return Err("Backup directory unavailable or moved".into());
        }
        Ok(dir.join(format!("OpenLark-{id}.olbak")))
    }
    fn request(
        &self,
        method: Method,
        account: &str,
        id: Uuid,
        body: Option<(&mut fs::File, [u8; 32])>,
    ) -> Result<Response> {
        if &Self::from_env()? != self {
            return Err("Configured S3 destination changed. Review the destination again.".into());
        }
        let config = configuration()?;
        let path = format!("/{}/openlark/{account}/{id}.olbak", config.bucket);
        let u = Url::parse(&config.endpoint).map_err(|_| "Invalid endpoint")?;
        let host = u
            .as_str()
            .trim_start_matches("https://")
            .trim_end_matches('/');
        let h = sign_s3_digest(
            method.as_str(),
            host,
            &path,
            &BTreeMap::new(),
            body.as_ref()
                .map(|(_, s)| *s)
                .unwrap_or_else(|| Sha256::digest([]).into()),
            &config.access_key,
            &config.secret_key,
            &config.region,
            chrono::Utc::now(),
        );
        let mut request = Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(900))
            .build()
            .map_err(|_| "Cannot initialize S3 client")?
            .request(method, format!("{}{path}", config.endpoint))
            .header("x-amz-content-sha256", h.payload_sha256)
            .header("x-amz-date", h.amz_date)
            .header("Authorization", h.authorization);
        if let Some((file, _)) = body {
            file.rewind().map_err(io_error)?;
            request = request
                .header("If-None-Match", "*")
                .body(file.try_clone().map_err(io_error)?);
        }
        let response = request.send().map_err(|_| "S3 connection failed")?;
        if !response.status().is_success() {
            return Err(format!("S3 returned HTTP {}", response.status().as_u16()));
        }
        Ok(response)
    }
    pub fn save(
        &self,
        account: &str,
        id: Uuid,
        source: &mut fs::File,
        hash: [u8; 32],
    ) -> Result<()> {
        source.rewind().map_err(io_error)?;
        match self {
            Self::Directory(dir) => {
                let dest = self.path(id)?;
                let mut file = tempfile::NamedTempFile::new_in(dir).map_err(io_error)?;
                std::io::copy(source, &mut file).map_err(io_error)?;
                file.as_file().sync_all().map_err(io_error)?;
                file.persist_noclobber(dest)
                    .map_err(|_| "Cannot save backup. Destination exists or is not writable.")?;
            }
            Self::S3 { .. } => {
                self.request(Method::PUT, account, id, Some((source, hash)))?;
            }
        }
        // Read back independently so a successful HTTP PUT is never mistaken for an intact archive.
        let mut stored = self.load(account, id)?;
        if digest(&mut stored)? != hash {
            return Err("Stored backup checksum mismatch".into());
        }
        Ok(())
    }
    pub fn load(&self, account: &str, id: Uuid) -> Result<fs::File> {
        match self {
            Self::Directory(_) => {
                let path = self.path(id)?;
                if path.is_symlink() {
                    return Err("Unexpected symbolic link".into());
                }
                fs::File::open(path).map_err(io_error)
            }
            Self::S3 { .. } => {
                let response = self.request(Method::GET, account, id, None)?;
                const MAX: u64 = 1_281 * 1024 * 1024;
                let mut file = tempfile::tempfile().map_err(io_error)?;
                if std::io::copy(&mut response.take(MAX + 1), &mut file).map_err(io_error)? > MAX {
                    return Err("Backup exceeds maximum size".into());
                }
                file.rewind().map_err(io_error)?;
                Ok(file)
            }
        }
    }
    pub fn prune(&self, account: &str, id: Uuid, expected: &str) -> Result<()> {
        // Only remove objects we created and can still authenticate.
        let mut file = self.load(account, id)?;
        if hex::encode(digest(&mut file)?) != expected {
            return Err("Changed backup retained for review".into());
        }
        drop(file);
        match self {
            Self::Directory(_) => fs::remove_file(self.path(id)?).map_err(io_error),
            Self::S3 { .. } => self.request(Method::DELETE, account, id, None).map(|_| ()),
        }
    }
}

pub fn digest(file: &mut fs::File) -> Result<[u8; 32]> {
    file.rewind().map_err(io_error)?;
    let mut state = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(io_error)?;
        if n == 0 {
            break;
        }
        state.update(&buf[..n])
    }
    Ok(state.finalize().into())
}
