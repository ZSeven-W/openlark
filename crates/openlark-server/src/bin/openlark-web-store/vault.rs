//! Keep workspace content, filenames and files confidential outside the service.
use super::{Error, Result};
use aes_gcm::{
    aead::{Aead, Payload},
    Aes256Gcm, KeyInit, Nonce,
};

pub struct Vault(Aes256Gcm);

impl Vault {
    pub fn new(key: &[u8]) -> Result<Self> {
        Aes256Gcm::new_from_slice(key)
            .map(Self)
            .map_err(|_| Error::Config)
    }

    pub fn seal(&self, label: &str, bytes: &[u8]) -> Result<Vec<u8>> {
        let iv = rand::random::<[u8; 12]>();
        let ciphertext = self
            .0
            .encrypt(
                Nonce::from_slice(&iv),
                Payload {
                    msg: bytes,
                    aad: label.as_bytes(),
                },
            )
            .map_err(|_| Error::Data)?;
        let mut out = Vec::with_capacity(12 + ciphertext.len());
        out.extend_from_slice(&iv);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    pub fn open(&self, label: &str, bytes: &[u8]) -> Result<Vec<u8>> {
        let (iv, msg) = bytes.split_at_checked(12).ok_or(Error::Data)?;
        self.0
            .decrypt(
                Nonce::from_slice(iv),
                Payload {
                    msg,
                    aad: label.as_bytes(),
                },
            )
            .map_err(|_| Error::Data)
    }
}

#[test]
fn vault_separates_spaces_and_revisions() {
    let vault = Vault::new(&[2; 32]).unwrap();
    let v = vault.seal("docs/a/2", b"example").unwrap();
    assert_eq!(vault.open("docs/a/2", &v).unwrap(), b"example");
    assert!(vault.open("docs/a/3", &v).is_err());
    assert!(vault.open("docs/b/2", &v).is_err());
    assert!(vault.open("docs/a/2", &[]).is_err());
}
