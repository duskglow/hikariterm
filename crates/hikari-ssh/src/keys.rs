//! The SSH key manager: generating, importing and loading private keys.
//!
//! Keys HikariTerm generates or imports by copy live in its own `keys`
//! directory in OpenSSH format. Keys can also be linked in place (for
//! example `~/.ssh/id_ed25519`), in which case HikariTerm only reads them.

use std::fs;
use std::path::{Path, PathBuf};

use russh::keys::ssh_key::private::{KeypairData, RsaKeypair};
use russh::keys::ssh_key::{Algorithm, EcdsaCurve, HashAlg, LineEnding, PrivateKey, PublicKey};
use serde::{Deserialize, Serialize};

use crate::SshError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyType {
    Ed25519,
    EcdsaP256,
    Rsa3072,
    Rsa4096,
}

/// Facts about a key, for the key list. Never includes private material.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfo {
    pub algorithm: String,
    /// SHA256 fingerprint as OpenSSH prints it.
    pub fingerprint: String,
    /// One line for authorized_keys: "ssh-ed25519 AAAA… comment".
    pub public_key: String,
    pub comment: String,
    pub encrypted: bool,
}

/// Why a key could not be loaded.
#[derive(Debug)]
pub enum LoadError {
    /// The key is encrypted and no passphrase (or a wrong one) was given.
    NeedsPassphrase,
    Other(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::NeedsPassphrase => f.write_str("the key needs its passphrase"),
            LoadError::Other(e) => f.write_str(e),
        }
    }
}

pub fn generate(
    kind: KeyType,
    comment: &str,
    passphrase: Option<&str>,
) -> Result<PrivateKey, SshError> {
    let mut rng = rand::rng();
    let mut key = match kind {
        KeyType::Ed25519 => PrivateKey::random(&mut rng, Algorithm::Ed25519),
        KeyType::EcdsaP256 => PrivateKey::random(
            &mut rng,
            Algorithm::Ecdsa {
                curve: EcdsaCurve::NistP256,
            },
        ),
        KeyType::Rsa3072 | KeyType::Rsa4096 => {
            let bits = if kind == KeyType::Rsa3072 { 3072 } else { 4096 };
            RsaKeypair::random(&mut rng, bits)
                .and_then(|k| PrivateKey::new(KeypairData::from(k), comment))
        }
    }
    .map_err(|e| SshError::Key(e.to_string()))?;
    key.set_comment(comment);
    match passphrase.filter(|p| !p.is_empty()) {
        Some(p) => key
            .encrypt(&mut rng, p)
            .map_err(|e| SshError::Key(e.to_string())),
        None => Ok(key),
    }
}

/// Public information about a key, from a (possibly encrypted) key object.
pub fn info(key: &PrivateKey) -> KeyInfo {
    public_info(key.public_key(), key.is_encrypted())
}

fn public_info(public: &PublicKey, encrypted: bool) -> KeyInfo {
    KeyInfo {
        algorithm: public.algorithm().as_str().to_string(),
        fingerprint: public.fingerprint(HashAlg::Sha256).to_string(),
        public_key: public.to_openssh().unwrap_or_default(),
        comment: public.comment().to_string(),
        encrypted,
    }
}

/// Writes a key in OpenSSH format, readable only by the current user where
/// the OS supports it.
pub fn write_key(path: &Path, key: &PrivateKey) -> Result<(), SshError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let text = key
        .to_openssh(LineEnding::LF)
        .map_err(|e| SshError::Key(e.to_string()))?;
    fs::write(path, text.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    // Also write the public half next to it, as ssh-keygen does.
    if let Ok(public) = key.public_key().to_openssh() {
        let _ = fs::write(path.with_extension("pub"), format!("{public}\n"));
    }
    Ok(())
}

/// Reads a key file without decrypting it, when the format allows. OpenSSH
/// keys keep the public half unencrypted; PuTTY and PEM keys need the
/// passphrase to show anything.
pub fn inspect_file(path: &Path, passphrase: Option<&str>) -> Result<KeyInfo, LoadError> {
    let text = fs::read_to_string(path)
        .map_err(|e| LoadError::Other(format!("{}: {e}", path.display())))?;
    if let Ok(key) = PrivateKey::from_openssh(&text) {
        return Ok(info(&key));
    }
    // Other formats: decoding needs the passphrase if the key is encrypted.
    let key = decode(&text, passphrase)?;
    Ok(info(&key))
}

/// Loads a key ready for signing.
pub fn load(path: &Path, passphrase: Option<&str>) -> Result<PrivateKey, LoadError> {
    let text = fs::read_to_string(path)
        .map_err(|e| LoadError::Other(format!("{}: {e}", path.display())))?;
    decode(&text, passphrase)
}

fn decode(text: &str, passphrase: Option<&str>) -> Result<PrivateKey, LoadError> {
    match russh::keys::decode_secret_key(text, passphrase) {
        Ok(k) if k.is_encrypted() => Err(LoadError::NeedsPassphrase),
        Ok(k) => Ok(k),
        Err(russh::keys::Error::KeyIsEncrypted) => Err(LoadError::NeedsPassphrase),
        // A wrong passphrase surfaces as a decryption or parse failure.
        Err(_) if passphrase.is_some() && looks_encrypted(text) => Err(LoadError::NeedsPassphrase),
        Err(e) => Err(LoadError::Other(e.to_string())),
    }
}

fn looks_encrypted(text: &str) -> bool {
    text.contains("ENCRYPTED")
        || text.contains("Encryption: aes")
        || PrivateKey::from_openssh(text)
            .map(|k| k.is_encrypted())
            .unwrap_or(false)
}

/// Copies a key into HikariTerm's key directory. OpenSSH keys are copied
/// byte for byte; PuTTY and PEM keys are converted to OpenSSH format and
/// re-encrypted with the same passphrase.
pub fn import_copy(
    src: &Path,
    dest: &Path,
    passphrase: Option<&str>,
) -> Result<KeyInfo, LoadError> {
    let text =
        fs::read_to_string(src).map_err(|e| LoadError::Other(format!("{}: {e}", src.display())))?;
    let key = match PrivateKey::from_openssh(&text) {
        Ok(k) => k,
        Err(_) => {
            let plain = decode(&text, passphrase)?;
            match passphrase.filter(|p| !p.is_empty()) {
                Some(p) => plain
                    .encrypt(&mut rand::rng(), p)
                    .map_err(|e| LoadError::Other(e.to_string()))?,
                None => plain,
            }
        }
    };
    write_key(dest, &key).map_err(|e| LoadError::Other(e.to_string()))?;
    Ok(info(&key))
}

/// Path for a managed key with id `id` in `dir`.
pub fn managed_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(id)
}

/// Deletes a managed key and its `.pub` file.
pub fn delete_managed(path: &Path) {
    let _ = fs::remove_file(path);
    let _ = fs::remove_file(path.with_extension("pub"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_write_inspect_load() {
        let dir = tempfile::tempdir().unwrap();
        for kind in [KeyType::Ed25519, KeyType::EcdsaP256] {
            let key = generate(kind, "test@hikari", None).unwrap();
            let path = dir.path().join(format!("{kind:?}"));
            write_key(&path, &key).unwrap();
            let i = inspect_file(&path, None).unwrap();
            assert!(!i.encrypted);
            assert_eq!(i.comment, "test@hikari");
            assert!(i.fingerprint.starts_with("SHA256:"));
            assert!(fs::read_to_string(path.with_extension("pub"))
                .unwrap()
                .starts_with(&i.algorithm));
            assert!(load(&path, None).is_ok());
        }
    }

    #[test]
    fn encrypted_keys_need_their_passphrase() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enc");
        let key = generate(KeyType::Ed25519, "enc", Some("correct horse")).unwrap();
        write_key(&path, &key).unwrap();

        // The public half is readable without the passphrase.
        let i = inspect_file(&path, None).unwrap();
        assert!(i.encrypted);
        assert!(matches!(load(&path, None), Err(LoadError::NeedsPassphrase)));
        assert!(matches!(
            load(&path, Some("wrong")),
            Err(LoadError::NeedsPassphrase)
        ));
        let loaded = load(&path, Some("correct horse")).unwrap();
        assert_eq!(
            loaded.public_key().fingerprint(HashAlg::Sha256).to_string(),
            i.fingerprint
        );
    }

    #[test]
    fn import_copy_keeps_openssh_keys() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        let dest = dir.path().join("keys").join("copy");
        write_key(&src, &generate(KeyType::Ed25519, "c", None).unwrap()).unwrap();
        let i = import_copy(&src, &dest, None).unwrap();
        assert_eq!(fs::read(&src).unwrap(), fs::read(&dest).unwrap());
        assert_eq!(i.comment, "c");
    }
}
