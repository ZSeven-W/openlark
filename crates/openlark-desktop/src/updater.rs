//! Stable GitHub releases only. Network and verification happen off the UI
//! thread. No app replacement while an editor has pending cloud changes.
use crate::cloud_api::browser;
use reqwest::blocking::Client;
use rfd::{MessageButtons, MessageDialog, MessageDialogResult};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    time::{Duration, Instant},
};

const API: &str = "https://api.github.com/repos/ZSeven-W/openlark/releases/latest";
const RELEASES: &str = "https://github.com/ZSeven-W/openlark/releases";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const LIMIT: u64 = 256 * 1024 * 1024;
type Result<T> = std::result::Result<T, ()>;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    state: String,
}
struct Candidate {
    version: Version,
    name: String,
    size: u64,
    sha: [u8; 32],
}
struct Staged {
    _dir: tempfile::TempDir,
    path: PathBuf,
    version: Version,
}

fn candidate(release: Release, os: &str, arch: &str) -> Result<Option<Candidate>> {
    let version = Version::parse(release.tag_name.strip_prefix('v').ok_or(())?).map_err(|_| ())?;
    if release.draft
        || release.prerelease
        || !version.pre.is_empty()
        || !version.build.is_empty()
        || version <= Version::parse(CURRENT).map_err(|_| ())?
    {
        return Ok(None);
    }
    let ext = match os {
        "windows" | "macos" => "zip",
        "linux" => "tar.gz",
        _ => return Err(()),
    };
    if !matches!(arch, "x86_64" | "aarch64") {
        return Err(());
    }
    let name = format!("openlark-desktop-v{version}-{os}-{arch}.{ext}");
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == name && a.state == "uploaded")
        .ok_or(())?;
    if !(1..=LIMIT).contains(&asset.size) {
        return Err(());
    }
    let mut sha = [0u8; 32];
    hex::decode_to_slice(
        asset
            .digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .ok_or(())?,
        &mut sha,
    )
    .map_err(|_| ())?;
    Ok(Some(Candidate {
        version,
        name,
        size: asset.size,
        sha,
    }))
}

fn client() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .user_agent(concat!("OpenLark-Updater/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() < 4
                && matches!(
                    attempt.url().host_str(),
                    Some(
                        "github.com"
                            | "objects.githubusercontent.com"
                            | "release-assets.githubusercontent.com"
                    )
                )
                && attempt.url().scheme() == "https"
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|_| ())
}
fn check() -> Result<Option<Candidate>> {
    let mut data = Vec::new();
    let response = client()?
        .get(API)
        .timeout(Duration::from_secs(18))
        .send()
        .map_err(|_| ())?;
    if response.status() != 200 {
        return Err(());
    }
    response
        .take(2 * 1024 * 1024)
        .read_to_end(&mut data)
        .map_err(|_| ())?;
    let release = serde_json::from_slice(&data).map_err(|_| ())?;
    candidate(release, std::env::consts::OS, std::env::consts::ARCH)
}
fn copy_verified(asset: &Candidate, input: impl Read, mut out: impl Write) -> Result<()> {
    let mut source = input.take(asset.size + 1);
    let mut digest = Sha256::new();
    let mut len = 0u64;
    let mut buf = [0; 65536];
    loop {
        let n = source.read(&mut buf).map_err(|_| ())?;
        if n == 0 {
            break;
        }
        len += n as u64;
        if len > asset.size {
            return Err(());
        }
        digest.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|_| ())?;
    }
    if len != asset.size || digest.finalize()[..] != asset.sha {
        return Err(());
    }
    out.flush().map_err(|_| ())
}

fn prepare(asset: Candidate) -> Result<Staged> {
    let dir = tempfile::Builder::new()
        .prefix("openlark-update-")
        .tempdir()
        .map_err(|_| ())?;
    let archive = dir.path().join(&asset.name);
    let url = format!("{RELEASES}/download/v{}/{}", asset.version, asset.name);
    let response = client()?.get(url).send().map_err(|_| ())?;
    if response.status() != 200 {
        return Err(());
    }
    copy_verified(
        &asset,
        response,
        fs::File::create(&archive).map_err(|_| ())?,
    )?;
    let path = unpack(&archive, dir.path(), &asset.version)?;
    Ok(Staged {
        _dir: dir,
        path,
        version: asset.version,
    })
}

#[cfg(target_os = "macos")]
fn run(cmd: &mut Command) -> Result<()> {
    if cmd.output().map_err(|_| ())?.status.success() {
        Ok(())
    } else {
        Err(())
    }
}

#[cfg(target_os = "macos")]
fn verify_app(app: &Path, version: &Version) -> Result<()> {
    if app.is_symlink() || !app.is_dir() {
        return Err(());
    }
    let requirement = r#"anchor apple generic and identifier "dev.openlark.desktop" and certificate leaf[subject.OU] = "CYHUA8SZF6" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"#;
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(format!("-R={requirement}"))
        .arg(app))?;
    run(Command::new("/usr/sbin/spctl")
        .args(["--assess", "--type", "execute"])
        .arg(app))?;
    let result = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .map_err(|_| ())?;
    if !result.status.success()
        || String::from_utf8_lossy(&result.stdout).trim() != version.to_string()
    {
        return Err(());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn unpack(archive: &Path, dir: &Path, version: &Version) -> Result<PathBuf> {
    run(Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(archive)
        .arg(dir))?;
    let app = dir.join("OpenLark.app");
    verify_app(&app, version)?;
    Ok(app)
}

#[cfg(any(target_os = "linux", windows))]
fn unpack(archive: &Path, dir: &Path, version: &Version) -> Result<PathBuf> {
    let src = fs::File::open(archive).map_err(|_| ())?;
    let dest = dir.join(if cfg!(windows) {
        "OpenLark.exe"
    } else {
        "openlark-desktop"
    });
    let mut out = fs::File::create(&dest).map_err(|_| ())?;
    #[cfg(windows)]
    {
        let _ = version;
        let mut zip = zip::ZipArchive::new(src).map_err(|_| ())?;
        let exe = zip.by_name("OpenLark.exe").map_err(|_| ())?;
        if !exe.is_file() || !matches!(exe.size(), 1..=LIMIT) {
            return Err(());
        }
        let n = exe.size();
        if std::io::copy(&mut exe.take(n + 1), &mut out).map_err(|_| ())? != n {
            return Err(());
        }
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        let name = format!(
            "openlark-desktop-v{version}-linux-{}/openlark-desktop",
            std::env::consts::ARCH
        );
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(src));
        let mut found = false;
        for entry in archive.entries().map_err(|_| ())? {
            let mut entry = entry.map_err(|_| ())?;
            if entry.path().map_err(|_| ())?.as_ref() != Path::new(&name) {
                continue;
            }
            if !entry.header().entry_type().is_file() || entry.size() == 0 || entry.size() > LIMIT {
                return Err(());
            }
            let size = entry.size();
            if std::io::copy(&mut entry, &mut out).map_err(|_| ())? != size {
                return Err(());
            }
            found = true;
            break;
        }
        if !found {
            return Err(());
        }
        out.set_permissions(fs::Permissions::from_mode(0o755))
            .map_err(|_| ())?;
    }
    out.sync_all().map_err(|_| ())?;
    Ok(dest)
}

#[cfg(target_os = "macos")]
fn installed_app() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let root = exe.ancestors().nth(3)?;
    if root.extension()? != "app" || exe != root.join("Contents/MacOS/openlark-desktop") {
        return None;
    }
    Some(root.to_owned())
}

#[cfg(target_os = "macos")]
fn install(staged: Staged) -> Result<()> {
    let current = installed_app().ok_or(())?;
    let dir = tempfile::Builder::new()
        .prefix(".openlark-")
        .tempdir_in(current.parent().ok_or(())?)
        .map_err(|_| ())?;
    let next = dir.path().join("OpenLark.app");
    let previous = dir.path().join("previous.app");
    run(Command::new("/usr/bin/ditto").arg(staged.path).arg(&next))?;
    verify_app(&next, &staged.version)?;
    fs::rename(&current, &previous).map_err(|_| ())?;
    if fs::rename(&next, &current).is_err() {
        if fs::rename(&previous, &current).is_err() {
            let _ = dir.keep();
        }
        return Err(());
    }
    if run(Command::new("/usr/bin/open").arg("-n").arg(&current)).is_err() {
        if fs::rename(&current, &next).is_err() || fs::rename(&previous, &current).is_err() {
            let _ = dir.keep();
        }
        return Err(());
    }
    Ok(())
}

#[cfg(any(target_os = "linux", windows))]
fn install(staged: Staged) -> Result<()> {
    let exe = std::env::current_exe().map_err(|_| ())?;
    self_replace::self_replace(&staged.path).map_err(|_| ())?;
    Command::new(exe).spawn().map_err(|_| ())?;
    Ok(())
}

fn confirm(description: &str) -> bool {
    MessageDialog::new()
        .set_title("OpenLark")
        .set_description(description)
        .set_buttons(MessageButtons::OkCancel)
        .show()
        == MessageDialogResult::Ok
}
fn message(text: &str) {
    MessageDialog::new()
        .set_title("OpenLark")
        .set_description(text)
        .show();
}
enum Event {
    Found(Option<Candidate>),
    Ready(Staged),
}

pub struct Updater {
    job: Option<mpsc::Receiver<Result<Event>>>,
    staged: Option<Staged>,
    next: Instant,
    manual: bool,
}

impl Default for Updater {
    fn default() -> Self {
        Self {
            job: None,
            staged: None,
            next: Instant::now() + Duration::from_secs(8),
            manual: false,
        }
    }
}
impl Updater {
    pub fn ready(&self) -> bool {
        self.staged.is_some() || self.job.is_some()
    }
    fn run(&mut self, task: impl FnOnce() -> Result<Event> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(task());
        });
    }
    pub fn poll(&mut self, manual: bool, clean: bool) -> bool {
        if let Some(rx) = &self.job {
            let result = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(_) => Err(()),
                Ok(r) => r,
            };
            self.job = None;
            match result {
                Ok(Event::Found(None)) if self.manual => {
                    message(&format!("当前已是最新稳定版 {CURRENT}。"))
                }
                Ok(Event::Found(Some(asset))) => {
                    self.run(move || prepare(asset).map(Event::Ready));
                }
                Ok(Event::Ready(update)) => self.staged = Some(update),
                Err(()) if self.manual => message("未能检查或验证更新。请稍后重试。"),
                _ => (),
            }
        }
        if self.staged.is_some() {
            if !clean {
                if manual {
                    message("更新已就绪，请先处理未同步的修改。")
                }
                return false;
            }
            let update = self.staged.take().unwrap();
            if !confirm(&format!(
                "OpenLark {} 已通过校验。现在重启并安装？",
                update.version
            )) {
                return false;
            }
            if install(update).is_ok() {
                return true;
            }
            if confirm("无法替换当前应用，是否打开官方下载页？") {
                let _ = browser(&format!("{RELEASES}/latest"));
            }
            return false;
        }
        if self.job.is_none()
            && (manual || (!cfg!(debug_assertions) && Instant::now() >= self.next))
        {
            self.next = Instant::now() + Duration::from_secs(24 * 3600);
            self.manual = manual;
            self.run(|| check().map(Event::Found));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release(tag: &str) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name: format!("openlark-desktop-{tag}-macos-aarch64.zip"),
                digest: Some(format!("sha256:{}", hex::encode(Sha256::digest(b"valid")))),
                size: 5,
                state: "uploaded".into(),
            }],
        }
    }
    #[test]
    fn stable_and_platform_checked_before_downloading() {
        for tag in ["v0.5.0", "v0.5.1", "v1.0.0-beta.3"] {
            assert!(candidate(release(tag), "macos", "aarch64")
                .unwrap()
                .is_none())
        }
        let mut draft = release("v9.0.0");
        draft.draft = true;
        assert!(candidate(draft, "macos", "aarch64").unwrap().is_none());
        assert!(candidate(release("v9.0.0"), "macos", "x86_64").is_err());
        let mut bad = release("v9.0.0");
        bad.assets[0].digest = None;
        assert!(candidate(bad, "macos", "aarch64").is_err());
        let asset = candidate(release("v9.0.0"), "macos", "aarch64")
            .unwrap()
            .unwrap();
        for bytes in ["v", "wrong", "valid2"] {
            assert!(copy_verified(&asset, bytes.as_bytes(), Vec::new()).is_err())
        }
        assert!(copy_verified(&asset, &b"valid"[..], Vec::new()).is_ok());
    }
}
