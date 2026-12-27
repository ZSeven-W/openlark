//! Write an encrypted rescue copy only when a hosted write fails.
//! No device bearer or provider credentials are serialized.
use aes_gcm::{
    aead::{Aead, Payload},
    Aes256Gcm, KeyInit, Nonce,
};
use openlark_core::model::WorkspaceSnapshot;
use std::{fs, io::Write, path::PathBuf};

fn file(account: &str) -> Option<PathBuf> {
    if account.len() != 64 || !account.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(
        std::env::home_dir()?
            .join(".openlark")
            .join(format!("recover-{account}.bin")),
    )
}
pub fn exists(account: &str) -> bool {
    file(account).is_some_and(|path| path.exists())
}
fn cipher(account: &str, create: bool) -> Option<Aes256Gcm> {
    let item = keyring::Entry::new("dev.openlark.recovery.v1", account).ok()?;
    let key = match item.get_password() {
        Ok(v) => v,
        Err(keyring::Error::NoEntry) if create => {
            let v = hex::encode(rand::random::<[u8; 32]>());
            item.set_password(&v).ok()?;
            v
        }
        _ => return None,
    };
    Aes256Gcm::new_from_slice(&hex::decode(key).ok()?).ok()
}
pub fn save(account: &str, base: &WorkspaceSnapshot, current: &WorkspaceSnapshot) -> Option<()> {
    let path = file(account)?;
    let data = serde_json::to_vec(&(base, current)).ok()?;
    let nonce = rand::random::<[u8; 12]>();
    let sealed = cipher(account, true)?
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &data,
                aad: account.as_bytes(),
            },
        )
        .ok()?;
    fs::create_dir_all(path.parent()?).ok()?;
    let mut file = tempfile::NamedTempFile::new_in(path.parent()?).ok()?;
    file.write_all(&nonce).ok()?;
    file.write_all(&sealed).ok()?;
    file.as_file().sync_all().ok()?;
    file.persist(path).ok()?;
    Some(())
}
pub fn load(account: &str) -> Option<(WorkspaceSnapshot, WorkspaceSnapshot)> {
    let data = fs::read(file(account)?).ok()?;
    let (nonce, sealed) = data.split_at_checked(12)?;
    let raw = cipher(account, false)?
        .decrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: sealed,
                aad: account.as_bytes(),
            },
        )
        .ok()?;
    serde_json::from_slice(&raw).ok()
}
pub fn clear(account: &str) {
    if let Some(path) = file(account) {
        let _ = fs::remove_file(path);
    }
}
