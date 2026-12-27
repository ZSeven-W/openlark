//! Framed AES-GCM for streamed backup data. Every frame is bound to its
//! position and the archive header. A mandatory, authenticated EOF frame
//! distinguishes a complete package from a valid but truncated prefix.
use super::*;
use aes_gcm::{
    aead::{Aead, Payload},
    Aes256Gcm, KeyInit, Nonce,
};
use std::io::{Read, Seek, Write};
const MAGIC: &[u8; 8] = b"OLBAK01\n";
const CHUNK: usize = 1024 * 1024;
const INVALID: &str = "Cannot authenticate backup. Check your recovery key and file.";
const SERVICE: &str = "dev.openlark.continuity.v1";

pub struct Secret(pub [u8; 32]);
impl Secret {
    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new_from_slice(&self.0).expect("length checked")
    }
    pub fn fingerprint(&self) -> [u8; 32] {
        Sha256::digest(self.0).into()
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        self.0.fill(0)
    }
}
fn parse_key(s: &str) -> Result<Secret> {
    let mut b = [0; 32];
    hex::decode_to_slice(s.trim(), &mut b).map_err(|_| INVALID)?;
    Ok(Secret(b))
}
pub fn stored(account: &str, create: bool) -> Result<Secret> {
    let e = keyring::Entry::new(SERVICE, account)
        .map_err(|_| "Cannot open the operating system keychain")?;
    match e.get_password() {
        Ok(s) => parse_key(&s),
        Err(keyring::Error::NoEntry) if create => {
            let key = Secret(rand::random());
            e.set_password(&hex::encode(key.0))
                .map_err(|_| "Could not save the backup key to the keychain")?;
            if stored(account, false)?.fingerprint() != key.fingerprint() {
                return Err("Keychain verification failed".into());
            }
            Ok(key)
        }
        _ => {
            Err("A functioning operating system keychain is required for encrypted backups".into())
        }
    }
}
pub fn save_key(account: &str) -> Result<()> {
    let key = stored(account, false)?;
    let path = rfd::FileDialog::new()
        .set_title("Save separately from your backups · 与备份分开保管")
        .set_file_name("OpenLark-recovery.olkey")
        .save_file()
        .ok_or("Cancelled")?;
    let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or("Invalid key destination")?)
        .map_err(io_error)?;
    writeln!(file, "{}", hex::encode(key.0)).map_err(io_error)?;
    file.as_file().sync_all().map_err(io_error)?;
    file.persist_noclobber(path)
        .map_err(|_| "Key file already exists, or location is read-only")?;
    Ok(())
}
pub fn recover(account: &str, path: &Path) -> Result<fs::File> {
    let mut source = fs::File::open(path).map_err(io_error)?;
    let mut header = [0u8; 40];
    source.read_exact(&mut header).map_err(|_| INVALID)?;
    if &header[..8] != MAGIC {
        return Err(INVALID.into());
    }
    let key = match stored(account, false) {
        Ok(key) if key.fingerprint() == header[8..] => key,
        _ => {
            let key_path = rfd::FileDialog::new()
                .set_title("Open recovery key · 选择恢复密钥")
                .add_filter("OpenLark", &["olkey"])
                .pick_file()
                .ok_or("Recovery key required")?;
            let mut s = String::new();
            fs::File::open(key_path)
                .map_err(io_error)?
                .take(80)
                .read_to_string(&mut s)
                .map_err(io_error)?;
            parse_key(&s)?
        }
    };
    source.rewind().map_err(io_error)?;
    open(&mut source, &key)
}
fn aad(head: &[u8], index: u64, size: u32) -> Vec<u8> {
    [head, &index.to_le_bytes(), &size.to_le_bytes()].concat()
}
pub fn encrypt(source: &mut fs::File, dest: &mut fs::File, key: &Secret) -> Result<()> {
    source.rewind().map_err(io_error)?;
    let id = rand::random::<[u8; 16]>();
    let head = [MAGIC.as_slice(), &key.fingerprint(), &id].concat();
    dest.write_all(&head).map_err(io_error)?;
    let cipher = key.cipher();
    let mut buf = vec![0; CHUNK];
    for i in 0.. {
        let size = source.read(&mut buf).map_err(io_error)?;
        let nonce = rand::random::<[u8; 12]>();
        let auth = aad(&head, i, size as u32);
        let sealed = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &buf[..size],
                    aad: &auth,
                },
            )
            .map_err(|_| "Failed to encrypt backup")?;
        dest.write_all(&(size as u32).to_le_bytes())
            .map_err(io_error)?;
        dest.write_all(&nonce).map_err(io_error)?;
        dest.write_all(&sealed).map_err(io_error)?;
        if size == 0 {
            break;
        }
    }
    dest.sync_all().map_err(io_error)?;
    Ok(())
}
pub fn open(source: &mut fs::File, key: &Secret) -> Result<fs::File> {
    source.rewind().map_err(io_error)?;
    let mut head = [0; 56];
    source.read_exact(&mut head).map_err(|_| INVALID)?;
    if &head[..8] != MAGIC || head[8..40] != key.fingerprint() {
        return Err(INVALID.into());
    }
    let cipher = key.cipher();
    let mut output = tempfile::tempfile().map_err(io_error)?;
    let mut total = 0;
    for i in 0.. {
        let mut len = [0; 4];
        source.read_exact(&mut len).map_err(|_| INVALID)?;
        let size = u32::from_le_bytes(len) as usize;
        total += size;
        if size > CHUNK || total > 1280 * CHUNK || i > 8192 {
            return Err(INVALID.into());
        }
        let mut nonce = [0; 12];
        source.read_exact(&mut nonce).map_err(|_| INVALID)?;
        let mut sealed = vec![0; size + 16];
        source.read_exact(&mut sealed).map_err(|_| INVALID)?;
        let auth = aad(&head, i, size as u32);
        let clear = cipher
            .decrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &sealed,
                    aad: &auth,
                },
            )
            .map_err(|_| INVALID)?;
        if size == 0 {
            if source.read(&mut [0]).map_err(io_error)? != 0 {
                return Err(INVALID.into());
            }
            break;
        }
        output.write_all(&clear).map_err(io_error)?;
    }
    output.rewind().map_err(io_error)?;
    Ok(output)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authenticated_stream_rejects_wrong_keys_truncation_and_tampering() {
        let key = Secret([2; 32]);
        let mut src = tempfile::tempfile().unwrap();
        let data = vec![b'A'; CHUNK + 900];
        src.write_all(&data).unwrap();
        let mut sealed = tempfile::tempfile().unwrap();
        encrypt(&mut src, &mut sealed, &key).unwrap();
        let mut raw = vec![];
        open(&mut sealed, &key)
            .unwrap()
            .read_to_end(&mut raw)
            .unwrap();
        assert_eq!(raw, data);
        assert!(open(&mut sealed, &Secret([1; 32])).is_err());
        let n = sealed.metadata().unwrap().len();
        sealed.seek(std::io::SeekFrom::Start(n)).unwrap();
        sealed.write_all(b"X").unwrap();
        assert!(open(&mut sealed, &key).is_err());
        sealed.set_len(n).unwrap();
        sealed.seek(std::io::SeekFrom::Start(100)).unwrap();
        sealed.read_exact(&mut raw[..1]).unwrap();
        sealed.seek(std::io::SeekFrom::Start(100)).unwrap();
        sealed.write_all(&[raw[0] ^ 1]).unwrap();
        assert!(open(&mut sealed, &key).is_err());
        sealed.set_len(n - 32).unwrap();
        assert!(open(&mut sealed, &key).is_err());
    }
}
