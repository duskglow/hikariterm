//! The SSH key manager: generating, importing and loading private keys.
//!
//! Keys HikariTerm generates or imports by copy live in its own `keys`
//! directory in OpenSSH format. Keys can also be linked in place (for
//! example `~/.ssh/id_ed25519`), in which case HikariTerm only reads them.

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use russh::keys::ssh_key::private::{KeypairData, RsaKeypair};
use russh::keys::ssh_key::{Algorithm, EcdsaCurve, HashAlg, LineEnding, PrivateKey, PublicKey};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::SshError;

const MAX_KEY_FILE_BYTES: u64 = 1024 * 1024;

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

/// Rejects key IDs that could traverse outside the managed `keys/` folder.
pub fn validate_key_id(id: &str) -> Result<(), SshError> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(SshError::Key("invalid managed key id".into()));
    }
    Ok(())
}

/// Appends `.pub` to a key path without replacing an existing extension.
pub fn pub_path(path: &Path) -> PathBuf {
    let mut os: OsString = path.as_os_str().to_os_string();
    os.push(".pub");
    PathBuf::from(os)
}

fn read_key_text(path: &Path) -> Result<Zeroizing<String>, LoadError> {
    let meta =
        fs::metadata(path).map_err(|e| LoadError::Other(format!("{}: {e}", path.display())))?;
    if meta.len() > MAX_KEY_FILE_BYTES {
        return Err(LoadError::Other(format!(
            "{}: file is too large to be an SSH key",
            path.display()
        )));
    }
    let text = fs::read_to_string(path)
        .map_err(|e| LoadError::Other(format!("{}: {e}", path.display())))?;
    Ok(Zeroizing::new(text))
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

#[cfg(windows)]
fn restrict_windows_acl(path: &Path) -> std::io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, ERROR_SUCCESS, HANDLE};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        GetSecurityDescriptorDacl, GetTokenInformation, TokenUser, ACL, DACL_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut needed: u32 = 0;
        let _ = GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
        let mut buf = vec![0u8; needed as usize];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr() as *mut c_void,
            needed,
            &mut needed,
        );
        CloseHandle(token);
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let user_sid = (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid;
        let mut sid_w: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(user_sid, &mut sid_w) == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut len = 0;
        while *sid_w.add(len) != 0 {
            len += 1;
        }
        let sid_str = String::from_utf16_lossy(std::slice::from_raw_parts(sid_w, len));
        LocalFree(sid_w as *mut c_void);

        let sddl = format!("D:P(A;;GA;;;{sid_str})(A;;GA;;;SY)");
        let sddl_w: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
        let mut sd: *mut c_void = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl_w.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        let mut dacl_present = 0;
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut dacl_defaulted = 0;
        let got_dacl =
            GetSecurityDescriptorDacl(sd, &mut dacl_present, &mut dacl, &mut dacl_defaulted);
        if got_dacl == 0 || dacl_present == 0 {
            LocalFree(sd);
            return Err(std::io::Error::last_os_error());
        }
        let mut path_w: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let status = SetNamedSecurityInfoW(
            path_w.as_mut_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dacl,
            std::ptr::null_mut(),
        );
        LocalFree(sd);
        if status != ERROR_SUCCESS {
            return Err(std::io::Error::from_raw_os_error(status as i32));
        }
        Ok(())
    }
}

/// Writes a key in OpenSSH format, readable only by the current user.
/// Sets directory permissions first and creates the key file with restrictive
/// permissions before writing any private key bytes.
pub fn write_key(path: &Path, key: &PrivateKey) -> Result<(), SshError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        #[cfg(windows)]
        {
            let _ = restrict_windows_acl(dir);
        }
    }
    let text = Zeroizing::new(
        key.to_openssh(LineEnding::LF)
            .map_err(|e| SshError::Key(e.to_string()))?
            .to_string(),
    );

    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(windows)]
    {
        let _ = restrict_windows_acl(path);
    }

    // Also write the public half next to it, as ssh-keygen does.
    if let Ok(public) = key.public_key().to_openssh() {
        let _ = fs::write(pub_path(path), format!("{public}\n"));
    }
    Ok(())
}

/// Reads a key file without decrypting it, when the format allows. OpenSSH
/// keys keep the public half unencrypted; PuTTY and PEM keys need the
/// passphrase to show anything.
pub fn inspect_file(path: &Path, passphrase: Option<&str>) -> Result<KeyInfo, LoadError> {
    let text = read_key_text(path)?;
    if let Ok(key) = PrivateKey::from_openssh(&text) {
        if key.is_encrypted() {
            if let Some(p) = passphrase.filter(|p| !p.is_empty()) {
                // Verify caller-supplied passphrase before accepting it.
                let _ = decode(&text, Some(p))?;
            }
        }
        return Ok(info(&key));
    }
    // Other formats: decoding needs the passphrase if the key is encrypted.
    let key = decode(&text, passphrase)?;
    Ok(info(&key))
}

/// Loads a key ready for signing.
pub fn load(path: &Path, passphrase: Option<&str>) -> Result<PrivateKey, LoadError> {
    let text = read_key_text(path)?;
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
    let text = read_key_text(src)?;
    let key = match PrivateKey::from_openssh(&text) {
        Ok(k) => {
            if k.is_encrypted() {
                if let Some(p) = passphrase.filter(|p| !p.is_empty()) {
                    let _ = decode(&text, Some(p))?;
                }
            }
            k
        }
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

/// Path for a managed key with validated id `id` in `dir`.
pub fn managed_path(dir: &Path, id: &str) -> Result<PathBuf, SshError> {
    validate_key_id(id)?;
    Ok(dir.join(id))
}

/// Deletes a managed key and its `.pub` file, strictly verifying it resides
/// inside `keys_dir` and is not a symlink.
pub fn delete_managed(keys_dir: &Path, id: &str) -> Result<(), SshError> {
    let path = managed_path(keys_dir, id)?;
    if let Ok(canonical_dir) = fs::canonicalize(keys_dir) {
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if meta.file_type().is_symlink() {
                return Err(SshError::Key(
                    "refusing to delete a symlink in keys directory".into(),
                ));
            }
            if let Some(parent) = path.parent() {
                let canonical_parent = fs::canonicalize(parent)?;
                if canonical_parent != canonical_dir {
                    return Err(SshError::Key(
                        "key path escapes the managed keys directory".into(),
                    ));
                }
            }
            fs::remove_file(&path)?;
        }
        let pub_file = pub_path(&path);
        if let Ok(meta) = fs::symlink_metadata(&pub_file) {
            if !meta.file_type().is_symlink() {
                let _ = fs::remove_file(&pub_file);
            }
        }
    }
    Ok(())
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
            assert!(fs::read_to_string(pub_path(&path))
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
        assert!(matches!(
            inspect_file(&path, Some("wrong")),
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

    #[test]
    fn managed_id_rejects_traversal() {
        let dir = tempfile::tempdir().unwrap();
        assert!(managed_path(dir.path(), "../evil").is_err());
        assert!(managed_path(dir.path(), "a\\b").is_err());
        assert!(managed_path(dir.path(), "a/b").is_err());
        assert!(managed_path(dir.path(), "").is_err());
        assert!(managed_path(dir.path(), "key-123_abc").is_ok());
    }
}
