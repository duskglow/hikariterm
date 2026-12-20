//! Host key checking. HikariTerm keeps its own known_hosts file (OpenSSH
//! format) and also trusts keys already in the user's `~/.ssh/known_hosts`,
//! which it reads but never modifies.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use hmac::{Hmac, KeyInit, Mac};
use parking_lot::Mutex;
use russh::keys::ssh_key::certificate::CertType;
use russh::keys::ssh_key::{Algorithm, HashAlg, PublicKey};
use russh::keys::PublicKeyOrCertificate;
use serde::Serialize;
use sha1::Sha1;

static KNOWN_HOSTS_LOCK: Mutex<()> = Mutex::new(());
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Trusted,
    Unknown,
    Changed { file: PathBuf, line: usize },
    Revoked { file: PathBuf, line: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    None,
    CertAuthority,
    Revoked,
}

struct ParsedLine {
    line_no: usize,
    marker: Marker,
    hosts: String,
    key: PublicKey,
}

/// The user's OpenSSH known_hosts file, if a home directory exists.
pub fn openssh_known_hosts() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".ssh").join("known_hosts"))
}

/// Normalizes a hostname (trims whitespace, strips surrounding IPv6 brackets).
pub fn normalize_host(host: &str) -> String {
    let trimmed = host.trim();
    trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed)
        .to_string()
}

fn host_pattern(host: &str, port: u16) -> String {
    let host = normalize_host(host);
    if port == 22 {
        host
    } else {
        format!("[{host}]:{port}")
    }
}

fn without_comment(key: &PublicKey) -> PublicKey {
    PublicKey::new(key.key_data().clone(), "")
}

/// OpenSSH glob matching (`*` and `?`), case-insensitive on ASCII hostnames.
fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_ascii_lowercase().chars().collect();
    let t: Vec<char> = text.to_ascii_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_pi, mut star_ti) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn matches_hashed(pattern: &str, candidate: &str) -> bool {
    let Some(rest) = pattern.strip_prefix("|1|") else {
        return false;
    };
    let Some((salt_b64, hash_b64)) = rest.split_once('|') else {
        return false;
    };
    let engine = base64::engine::general_purpose::STANDARD;
    let Ok(salt) = engine.decode(salt_b64) else {
        return false;
    };
    let Ok(expected) = engine.decode(hash_b64) else {
        return false;
    };
    let Ok(mut mac) = <Hmac<Sha1> as KeyInit>::new_from_slice(&salt) else {
        return false;
    };
    mac.update(candidate.to_ascii_lowercase().as_bytes());
    mac.verify_slice(&expected).is_ok()
}

fn pattern_matches_host(pattern: &str, host: &str, port: u16) -> bool {
    let primary = host_pattern(host, port);
    let bracketed = format!("[{}]:{port}", normalize_host(host));
    let candidates: &[&str] = if port == 22 {
        &[primary.as_str(), bracketed.as_str()]
    } else {
        &[primary.as_str()]
    };
    if pattern.starts_with("|1|") {
        candidates.iter().any(|c| matches_hashed(pattern, c))
    } else {
        candidates.iter().any(|c| glob_match(pattern, c))
    }
}

/// Evaluates an OpenSSH comma-separated host pattern list (including `!` negation).
fn hosts_field_matches(hosts: &str, host: &str, port: u16) -> bool {
    let mut matched = false;
    for raw in hosts.split(',') {
        if raw.is_empty() {
            continue;
        }
        if let Some(neg) = raw.strip_prefix('!') {
            if pattern_matches_host(neg, host, port) {
                return false;
            }
        } else if pattern_matches_host(raw, host, port) {
            matched = true;
        }
    }
    matched
}

fn parse_file(path: &Path) -> Vec<ParsedLine> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_ascii_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        let (marker, hosts) = match first {
            "@revoked" => match parts.next() {
                Some(h) => (Marker::Revoked, h),
                None => continue,
            },
            "@cert-authority" => match parts.next() {
                Some(h) => (Marker::CertAuthority, h),
                None => continue,
            },
            h if h.starts_with('@') => continue,
            h => (Marker::None, h),
        };
        let Some(_alg) = parts.next() else {
            continue;
        };
        let Some(b64) = parts.next() else {
            continue;
        };
        // Per-line fault isolation: skip unparseable/unsupported lines rather
        // than aborting verification for the entire known_hosts file.
        let Ok(key) = russh::keys::parse_public_key_base64(b64) else {
            continue;
        };
        out.push(ParsedLine {
            line_no: idx + 1,
            marker,
            hosts: hosts.to_string(),
            key: without_comment(&key),
        });
    }
    out
}

/// Checks a raw public key for `host:port`.
pub fn check(own: &Path, extra: Option<&Path>, host: &str, port: u16, key: &PublicKey) -> Verdict {
    check_key_data(own, extra, host, port, &without_comment(key))
}

/// Checks a server public key or OpenSSH host certificate against HikariTerm's
/// `known_hosts` and (read-only) `~/.ssh/known_hosts`.
pub fn check_server_key(
    own: &Path,
    extra: Option<&Path>,
    host: &str,
    port: u16,
    server_key: &PublicKeyOrCertificate,
) -> Verdict {
    match server_key {
        PublicKeyOrCertificate::PublicKey { key, .. } => {
            check_key_data(own, extra, host, port, &without_comment(key))
        }
        PublicKeyOrCertificate::Certificate(cert) => {
            let embedded = PublicKey::new(cert.public_key().clone(), "");
            let ca_key = PublicKey::new(cert.signature_key().clone(), "");

            // First check @revoked against both embedded host key and signing CA key.
            for path in std::iter::once(own).chain(extra) {
                for entry in parse_file(path) {
                    if entry.marker == Marker::Revoked
                        && hosts_field_matches(&entry.hosts, host, port)
                        && (entry.key == embedded || entry.key == ca_key)
                    {
                        return Verdict::Revoked {
                            file: path.to_path_buf(),
                            line: entry.line_no,
                        };
                    }
                }
            }

            // Verify OpenSSH host certificate against any matching @cert-authority.
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let norm_host = normalize_host(host);
            let principals_ok = cert.valid_principals().is_empty()
                || cert
                    .valid_principals()
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(&norm_host));
            let time_ok = now >= cert.valid_after() && now <= cert.valid_before();
            if cert.cert_type() == CertType::Host && principals_ok && time_ok {
                for path in std::iter::once(own).chain(extra) {
                    for entry in parse_file(path) {
                        let ca_fp = entry.key.fingerprint(HashAlg::Sha256);
                        if entry.marker == Marker::CertAuthority
                            && hosts_field_matches(&entry.hosts, host, port)
                            && entry.key == ca_key
                            && cert.validate(std::slice::from_ref(&ca_fp)).is_ok()
                        {
                            return Verdict::Trusted;
                        }
                    }
                }
            }

            // Otherwise check the embedded host key like a normal host key.
            check_key_data(own, extra, host, port, &embedded)
        }
    }
}

fn check_key_data(
    own: &Path,
    extra: Option<&Path>,
    host: &str,
    port: u16,
    key: &PublicKey,
) -> Verdict {
    let own_entries = parse_file(own);
    let extra_entries = extra.map(parse_file).unwrap_or_default();

    // 1. Hard-reject any @revoked key in either file.
    for (path, entries) in
        std::iter::once((own, &own_entries)).chain(extra.map(|p| (p, &extra_entries)))
    {
        for e in entries {
            if e.marker == Marker::Revoked
                && hosts_field_matches(&e.hosts, host, port)
                && &e.key == key
            {
                return Verdict::Revoked {
                    file: path.to_path_buf(),
                    line: e.line_no,
                };
            }
        }
    }

    // 2. HikariTerm's own file wins: if it has ANY entries for (host, port),
    // do not fall through to ~/.ssh/known_hosts, and treat any mismatch (even
    // of a different key algorithm) as Changed rather than Unknown.
    let mut own_mismatch: Option<usize> = None;
    for e in &own_entries {
        if e.marker != Marker::None || !hosts_field_matches(&e.hosts, host, port) {
            continue;
        }
        if &e.key == key {
            return Verdict::Trusted;
        }
        own_mismatch.get_or_insert(e.line_no);
    }
    if let Some(line) = own_mismatch {
        return Verdict::Changed {
            file: own.to_path_buf(),
            line,
        };
    }

    // 3. Fall back to ~/.ssh/known_hosts (read-only).
    if let Some(extra_path) = extra {
        let mut extra_mismatch: Option<usize> = None;
        for e in &extra_entries {
            if e.marker != Marker::None || !hosts_field_matches(&e.hosts, host, port) {
                continue;
            }
            if &e.key == key {
                return Verdict::Trusted;
            }
            extra_mismatch.get_or_insert(e.line_no);
        }
        if let Some(line) = extra_mismatch {
            return Verdict::Changed {
                file: extra_path.to_path_buf(),
                line,
            };
        }
    }

    Verdict::Unknown
}

/// Returns known key algorithms for `(host, port)` so the SSH handshake prefers
/// them, preventing unnecessary algorithm mismatches on multi-key servers.
pub fn preferred_algorithms(
    own: &Path,
    extra: Option<&Path>,
    host: &str,
    port: u16,
) -> Vec<Algorithm> {
    let mut algs = Vec::new();
    let collect = |entries: &[ParsedLine], out: &mut Vec<Algorithm>| {
        for e in entries {
            if e.marker == Marker::None && hosts_field_matches(&e.hosts, host, port) {
                let alg = e.key.algorithm();
                if !out.contains(&alg) {
                    out.push(alg);
                }
            }
        }
    };
    let own_entries = parse_file(own);
    collect(&own_entries, &mut algs);
    if algs.is_empty() {
        if let Some(extra_path) = extra {
            let extra_entries = parse_file(extra_path);
            collect(&extra_entries, &mut algs);
        }
    }
    algs
}

fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(
        "{}.{}-{seq}.tmp",
        path.file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_default(),
        std::process::id()
    ));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let write_res = (|| -> std::io::Result<()> {
        let mut f = opts.open(&tmp)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Records `key` for `host:port` in HikariTerm's file, replacing any older
/// entry for the same host and key type.
pub fn remember(own: &Path, host: &str, port: u16, key: &PublicKey) -> Result<(), String> {
    let norm = normalize_host(host);
    if norm.is_empty()
        || norm
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == ',')
    {
        return Err("invalid host name for known_hosts".into());
    }
    let _guard = KNOWN_HOSTS_LOCK.lock();
    let pattern = host_pattern(&norm, port);
    let key = without_comment(key);
    let key_str = key.to_openssh().map_err(|e| e.to_string())?;
    let alg_owned = key.algorithm();
    let alg = alg_owned.as_str();

    let existing = match fs::read_to_string(own) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    let (mut out, _) = filter_lines(&existing, &pattern, Some(alg));
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!("{pattern} {key_str}\n"));
    write_atomic(own, &out).map_err(|e| e.to_string())
}

fn filter_lines(text: &str, pattern: &str, algorithm: Option<&str>) -> (String, usize) {
    let mut removed = 0usize;
    let mut kept = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            kept.push(line.to_string());
            continue;
        }
        let mut parts = trimmed.split_ascii_whitespace();
        let Some(first) = parts.next() else {
            kept.push(line.to_string());
            continue;
        };
        let (marker_prefix, hosts) = if first.starts_with('@') {
            match parts.next() {
                Some(h) => (Some(first), h),
                None => {
                    kept.push(line.to_string());
                    continue;
                }
            }
        } else {
            (None, first)
        };
        let Some(alg) = parts.next() else {
            kept.push(line.to_string());
            continue;
        };
        let rest: Vec<&str> = parts.collect();
        let alg_matches = algorithm.is_none_or(|a| a == alg);
        let host_list: Vec<&str> = hosts.split(',').collect();
        if alg_matches && host_list.iter().any(|h| h.eq_ignore_ascii_case(pattern)) {
            removed += 1;
            let remaining: Vec<&str> = host_list
                .into_iter()
                .filter(|h| !h.eq_ignore_ascii_case(pattern))
                .collect();
            if !remaining.is_empty() {
                let mut rebuilt = String::new();
                if let Some(m) = marker_prefix {
                    rebuilt.push_str(m);
                    rebuilt.push(' ');
                }
                rebuilt.push_str(&remaining.join(","));
                rebuilt.push(' ');
                rebuilt.push_str(alg);
                for r in rest {
                    rebuilt.push(' ');
                    rebuilt.push_str(r);
                }
                kept.push(rebuilt);
            }
        } else {
            kept.push(line.to_string());
        }
    }
    let mut out = kept.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    (out, removed)
}

/// Removes entries for `host:port` from HikariTerm's file, optionally only
/// those of one key algorithm. Preserves other hosts on comma-separated lines.
/// Returns how many entries were removed.
pub fn remove(
    own: &Path,
    host: &str,
    port: u16,
    algorithm: Option<&str>,
) -> std::io::Result<usize> {
    let _guard = KNOWN_HOSTS_LOCK.lock();
    let text = match fs::read_to_string(own) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    let pattern = host_pattern(host, port);
    let (out, removed) = filter_lines(&text, &pattern, algorithm);
    if removed > 0 {
        write_atomic(own, &out)?;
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
    parse_file(own)
        .into_iter()
        .filter(|e| e.marker == Marker::None)
        .map(|e| {
            let first = e.hosts.split(',').next().unwrap_or_default();
            let (host, port) = match first.strip_prefix('[').and_then(|s| s.split_once("]:")) {
                Some((h, p)) => (h.to_string(), p.parse().unwrap_or(22)),
                None => (first.to_string(), 22),
            };
            KnownHost {
                hosts: e.hosts,
                host,
                port,
                algorithm: e.key.algorithm().as_str().to_string(),
                fingerprint: e.key.fingerprint(HashAlg::Sha256).to_string(),
            }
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

    #[test]
    fn algorithm_mismatch_is_changed_and_does_not_fall_through() {
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("own");
        let extra = dir.path().join("extra");
        let ed = generate(KeyType::Ed25519, "ed", None).unwrap();
        let ecdsa = generate(KeyType::EcdsaP256, "ec", None).unwrap();

        remember(&extra, "srv", 22, ecdsa.public_key()).unwrap();
        remember(&own, "srv", 22, ed.public_key()).unwrap();

        // Presenting old ECDSA key from extra must be Changed (not Trusted via extra, not Unknown).
        assert!(matches!(
            check(&own, Some(&extra), "srv", 22, ecdsa.public_key()),
            Verdict::Changed { .. }
        ));
    }

    #[test]
    fn revoked_marker_blocks_key() {
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("own");
        let extra = dir.path().join("extra");
        let k = generate(KeyType::Ed25519, "k", None).unwrap();
        let pub_s = without_comment(k.public_key()).to_openssh().unwrap();
        fs::write(&extra, format!("@revoked srv {pub_s}\n")).unwrap();
        assert!(matches!(
            check(&own, Some(&extra), "srv", 22, k.public_key()),
            Verdict::Revoked { .. }
        ));
    }

    #[test]
    fn multi_host_remove_preserves_other_hosts() {
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("own");
        let k = generate(KeyType::Ed25519, "k", None).unwrap();
        let pub_s = without_comment(k.public_key()).to_openssh().unwrap();
        fs::write(&own, format!("a.example,b.example {pub_s}\n")).unwrap();
        assert_eq!(remove(&own, "a.example", 22, None).unwrap(), 1);
        assert_eq!(
            check(&own, None, "a.example", 22, k.public_key()),
            Verdict::Unknown
        );
        assert_eq!(
            check(&own, None, "b.example", 22, k.public_key()),
            Verdict::Trusted
        );
    }
}
