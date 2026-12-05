//! Passwords and key passphrases in the OS credential store (Windows
//! Credential Manager, macOS Keychain, Secret Service on Linux). Nothing
//! secret is ever written to HikariTerm's own files.

const SERVICE: &str = "HikariTerm";

fn entry(id: &str) -> Option<keyring::Entry> {
    keyring::Entry::new(SERVICE, id).ok()
}

/// Account name for a saved session's SSH password.
pub fn password_id(session_id: &str) -> String {
    format!("ssh-password:{session_id}")
}

/// Account name for a key file's passphrase.
pub fn passphrase_id(key_id: &str) -> String {
    format!("key-passphrase:{key_id}")
}

pub fn get(id: &str) -> Option<String> {
    entry(id)?.get_password().ok()
}

pub fn set(id: &str, value: &str) -> Result<(), String> {
    entry(id)
        .ok_or_else(|| "the system credential store is not available".to_string())?
        .set_password(value)
        .map_err(|e| e.to_string())
}

/// Removes a secret; removing one that does not exist is not an error.
pub fn delete(id: &str) {
    if let Some(e) = entry(id) {
        let _ = e.delete_credential();
    }
}

pub fn exists(id: &str) -> bool {
    get(id).is_some()
}
