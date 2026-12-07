//! Host key checking. HikariTerm keeps its own known_hosts file (OpenSSH
//! format) and also trusts keys already in the user's `~/.ssh/known_hosts`,
//! which it reads but never modifies.

use std::fs;
use std::path::{Path, PathBuf};

use russh::keys::known_hosts::{check_known_hosts_path, learn_known_hosts_path};
use russh::keys::ssh_key::{HashAlg, PublicKey};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Trusted,
    Unknown,
    Changed { file: PathBuf, line: usize },
}

/// The user's OpenSSH known_hosts file, if a home directory exists.
pub fn openssh_known_hosts() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".ssh").join("known_hosts"))
}

/// Checks `key` for `host:port`. HikariTerm's own file wins, so replacing a
/// changed key there also overrides an old entry in `~/.ssh/known_hosts`.
pub fn check(own: &Path, extra: Option<&Path>, host: &str, port: u16, key: &PublicKey) -> Verdict {
    // russh compares whole keys, comment included; known_hosts has none.
    let key = &without_comment(key);
    match check_known_hosts_path(host, port, key, own) {
        Ok(true) => return Verdict::Trusted,
        Err(russh::keys::Error::KeyChanged { line }) => {
            return Verdict::Changed {
                file: own.to_path_buf(),
                line,
            };
        }
        _ => {}
    }
    if let Some(extra) = extra {
        match check_known_hosts_path(host, port, key, extra) {
            Ok(true) => return Verdict::Trusted,
            Err(russh::keys::Error::KeyChanged { line }) => {
                return Verdict::Changed {
                    file: extra.to_path_buf(),
                    line,
                };
            }
            _ => {}
        }
    }
    Verdict::Unknown
}

/// Records `key` for `host:port` in HikariTerm's file, replacing any older
/// entry for the same host and key type.
pub fn remember(own: &Path, host: &str, port: u16, key: &PublicKey) -> Result<(), String> {
    remove(own, host, port, Some(key.algorithm().as_str())).map_err(|e| e.to_string())?;
    learn_known_hosts_path(host, port, &without_comment(key), own).map_err(|e| e.to_string())
}

fn without_comment(key: &PublicKey) -> PublicKey {
    PublicKey::new(key.key_data().clone(), "")
}

fn host_pattern(host: &str, port: u16) -> String {
    if port == 22 {
        host.to_string()
    } else {
        format!("[{host}]:{port}")
    }
}

/// Removes entries for `host:port` from HikariTerm's file, optionally only
/// those of one key algorithm. Returns how many lines were removed.
pub fn remove(
    own: &Path,
    host: &str,
    port: u16,
    algorithm: Option<&str>,
) -> std::io::Result<usize> {
    let text = match fs::read_to_string(own) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    let pattern = host_pattern(host, port);
    let mut removed = 0;
    let kept: Vec<&str> = text
        .lines()
        .filter(|line| {
            let mut parts = line.split_whitespace();
            let (Some(hosts), Some(alg)) = (parts.next(), parts.next()) else {
                return true;
            };
            let matches =
                hosts.split(',').any(|h| h == pattern) && algorithm.is_none_or(|a| a == alg);
            if matches {
                removed += 1;
            }
            !matches
        })
        .collect();
    if removed > 0 {
        let mut out = kept.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        fs::write(own, out)?;
    }
    Ok(removed)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownHost {
    /// As written in the file, e.g. "example.com" or "[example.com]:2222".
    pub hosts: String,
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint: String,
}

/// Entries in HikariTerm's known_hosts file, for the settings page.
pub fn list(own: &Path) -> Vec<KnownHost> {
    let Ok(text) = fs::read_to_string(own) else {
        return Vec::new();
    };
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let hosts = parts.next()?.to_string();
            let algorithm = parts.next()?.to_string();
            let b64 = parts.next()?;
            let key = russh::keys::parse_public_key_base64(b64).ok()?;
            let first = hosts.split(',').next().unwrap_or_default();
            let (host, port) = match first.strip_prefix('[').and_then(|s| s.split_once("]:")) {
                Some((h, p)) => (h.to_string(), p.parse().unwrap_or(22)),
                None => (first.to_string(), 22),
            };
            Some(KnownHost {
                hosts,
                host,
                port,
                algorithm,
                fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{generate, KeyType};

    #[test]
    fn remember_check_change_and_remove() {
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("known_hosts");
        let a = generate(KeyType::Ed25519, "a", None).unwrap();
        let b = generate(KeyType::Ed25519, "b", None).unwrap();
        let (ka, kb) = (a.public_key(), b.public_key());

        assert_eq!(check(&own, None, "h", 2222, ka), Verdict::Unknown);
        remember(&own, "h", 2222, ka).unwrap();
        assert_eq!(check(&own, None, "h", 2222, ka), Verdict::Trusted);
        assert!(matches!(
            check(&own, None, "h", 2222, kb),
            Verdict::Changed { .. }
        ));
        // Another port is a different host.
        assert_eq!(check(&own, None, "h", 22, ka), Verdict::Unknown);

        // Replacing swaps the key instead of adding a second one.
        remember(&own, "h", 2222, kb).unwrap();
        assert_eq!(check(&own, None, "h", 2222, kb), Verdict::Trusted);
        let entries = list(&own);
        assert_eq!(entries.len(), 1);
        assert_eq!((entries[0].host.as_str(), entries[0].port), ("h", 2222));

        assert_eq!(remove(&own, "h", 2222, None).unwrap(), 1);
        assert!(list(&own).is_empty());
    }
}
