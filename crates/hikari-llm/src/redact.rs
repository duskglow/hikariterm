//! Masks likely secrets in terminal text before it is sent to an AI
//! provider or MCP client. Pattern-based, so it errs toward masking: a false
//! positive costs a little context, a miss could leak a credential.

use std::sync::OnceLock;

use regex::Regex;

pub const MASK: &str = "[REDACTED]";

struct Rule {
    re: Regex,
    /// Capture group holding the secret; 0 masks the whole match.
    group: usize,
}

fn rules() -> &'static [Rule] {
    static RULES: OnceLock<Vec<Rule>> = OnceLock::new();
    RULES.get_or_init(|| {
        let r = |pattern: &str, group: usize| Rule {
            re: Regex::new(pattern).expect("redaction pattern"),
            group,
        };
        vec![
            // Complete PEM / PGP private keys, whole block.
            r(
                r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----.*?-----END [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----",
                0,
            ),
            // Truncated PEM / PGP private key blocks (missing END marker due to selection/line slicing).
            r(
                r"(?m)^-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----(?:\r?\n[^\r\n]+)+",
                0,
            ),
            // PuTTY .ppk private keys (complete or truncated).
            r(
                r"(?m)^PuTTY-User-Key-File-[^\r\n]+(?:\r?\n[^\r\n]+)+",
                0,
            ),
            // Provider and platform tokens with recognizable prefixes.
            r(r"\bsk-ant-[A-Za-z0-9_\-]{20,}", 0),
            r(r"\bsk-(?:proj-)?[A-Za-z0-9_\-]{20,}", 0),
            r(r"\b(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{16,}\b", 0),
            r(r"\bwhsec_[A-Za-z0-9]{20,}\b", 0),
            r(r"\bgh[pousr]_[A-Za-z0-9]{30,}\b", 0),
            r(r"\bgithub_pat_[A-Za-z0-9_]{30,}\b", 0),
            r(r"\bglpat-[A-Za-z0-9_\-]{20,}\b", 0),
            r(r"\bxox[abprs]-[A-Za-z0-9\-]{10,}", 0),
            r(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", 0),
            r(r"\bAIza[0-9A-Za-z_\-]{35}\b", 0),
            r(r"\bnpm_[A-Za-z0-9]{20,}\b", 0),
            r(r"\bpypi-[A-Za-z0-9_\-]{20,}\b", 0),
            r(r"\bhf_[A-Za-z0-9]{20,}\b", 0),
            r(r"\bSG\.[A-Za-z0-9_\-]{16,}\.[A-Za-z0-9_\-]{16,}\b", 0),
            r(r"\bhvs\.[A-Za-z0-9_\-]{16,}\b", 0),
            // JSON Web Tokens.
            r(r"\beyJ[A-Za-z0-9_\-]{8,}\.eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}", 0),
            // Authorization and Cookie headers.
            r(r"(?i)\b(?:bearer|basic|token)\s+([A-Za-z0-9._~+/\-]{8,}=*)", 1),
            r(r"(?im)^(?:cookie|set-cookie)\s*:\s*([^\r\n]+)", 1),
            // Credentials inside URLs: scheme://[user]:secret@host (including empty username like redis://:pass@host)
            r(r"(?i)\b[a-z][a-z0-9+.\-]*://[^\s:/@]*:([^\s@/]+)@", 1),
            // Common CLI secret flags: sshpass -p SECRET, curl -u user:SECRET
            r(r#"(?i)\bsshpass\s+-p\s+["']?([^\s"']+)["']?"#, 1),
            r(r#"(?i)\bcurl\b[^\r\n]*?(?:--user|-u)\s+["']?[^\s:"']*:([^\s"']+)["']?"#, 1),
            // Quoted key = value / key: value for secret-sounding names (including spaces in passphrases).
            r(
                r#"(?i)\b[A-Za-z0-9_.\-]*(?:password|passwd|pwd|passphrase|secret|token|api[_\-]?key|access[_\-]?key|private[_\-]?key|client[_\-]?secret|credential|account[_\-]?key|sharedaccesskey|signing[_\-]?key|master[_\-]?key|session[_\-]?id)[A-Za-z0-9_.\-]*["']?\s*[:=]\s*"([^"\r\n]{4,})""#,
                1,
            ),
            r(
                r#"(?i)\b[A-Za-z0-9_.\-]*(?:password|passwd|pwd|passphrase|secret|token|api[_\-]?key|access[_\-]?key|private[_\-]?key|client[_\-]?secret|credential|account[_\-]?key|sharedaccesskey|signing[_\-]?key|master[_\-]?key|session[_\-]?id)[A-Za-z0-9_.\-]*["']?\s*[:=]\s*'([^'\r\n]{4,})'"#,
                1,
            ),
            // Unquoted key = value / key: value / KEY=value for secret-sounding names.
            r(
                r#"(?i)\b[A-Za-z0-9_.\-]*(?:password|passwd|pwd|passphrase|secret|token|api[_\-]?key|access[_\-]?key|private[_\-]?key|client[_\-]?secret|credential|account[_\-]?key|sharedaccesskey|signing[_\-]?key|master[_\-]?key|session[_\-]?id)[A-Za-z0-9_.\-]*["']?\s*[:=]\s*([^\s"',;]{4,})"#,
                1,
            ),
            // Connection strings: Password=...;
            r(r"(?i)\b(?:password|pwd)\s*=\s*([^;\s]+)", 1),
        ]
    })
}

/// Returns the text with secrets masked, and how many distinct secret spans
/// were masked. Matches all rules against the original text and merges
/// overlapping spans in a single pass so earlier rules cannot partially hide
/// a compound secret from later rules.
pub fn redact(text: &str) -> (String, usize) {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for rule in rules() {
        for caps in rule.re.captures_iter(text) {
            if let Some(m) = caps.get(rule.group) {
                if m.start() < m.end() && m.as_str() != MASK {
                    spans.push((m.start(), m.end()));
                }
            }
        }
    }
    if spans.is_empty() {
        return (text.to_string(), 0);
    }
    spans.sort_unstable_by_key(|&(start, end)| (start, std::cmp::Reverse(end)));
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(spans.len());
    for (start, end) in spans {
        if let Some(last) = merged.last_mut() {
            if start <= last.1 {
                if end > last.1 {
                    last.1 = end;
                }
                continue;
            }
        }
        merged.push((start, end));
    }

    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for &(start, end) in &merged {
        out.push_str(&text[pos..start]);
        out.push_str(MASK);
        pos = end;
    }
    out.push_str(&text[pos..]);
    (out, merged.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn masked(s: &str) -> String {
        redact(s).0
    }

    #[test]
    fn masks_common_secrets() {
        assert_eq!(
            masked("export AWS_SECRET_ACCESS_KEY=abcd1234efgh5678"),
            "export AWS_SECRET_ACCESS_KEY=[REDACTED]"
        );
        assert_eq!(masked("password: hunter2!!"), "password: [REDACTED]");
        assert_eq!(
            masked(r#"{"api_key": "abc123def456"}"#),
            r#"{"api_key": "[REDACTED]"}"#
        );
        assert_eq!(
            masked(r#"passphrase = "correct horse battery staple""#),
            r#"passphrase = "[REDACTED]""#
        );
        assert_eq!(
            masked("Authorization: Bearer abcdefghijklmnop1234"),
            "Authorization: Bearer [REDACTED]"
        );
        assert_eq!(
            masked("Authorization: Basic YWRtaW46YWRtaW4="),
            "Authorization: Basic [REDACTED]"
        );
        assert_eq!(
            masked("git clone https://me:s3cr3tpass@github.com/x/y"),
            "git clone https://me:[REDACTED]@github.com/x/y"
        );
        assert_eq!(
            masked("redis://:s3cr3tpass@127.0.0.1:6379"),
            "redis://:[REDACTED]@127.0.0.1:6379"
        );
        assert_eq!(
            masked("key AKIAIOSFODNN7EXAMPLE used"),
            "key [REDACTED] used"
        );
        assert_eq!(
            masked("TOKEN=AKIAIOSFODNN7EXAMPLE:my_extra_secret"),
            "TOKEN=[REDACTED]"
        );
        assert_eq!(
            masked("Server=db;User Id=sa;Password=P@ss;"),
            "Server=db;User Id=sa;Password=[REDACTED];"
        );
        assert!(masked("ghp_abcdefghijklmnopqrstuvwxyz0123456789").contains(MASK));
        assert!(masked("sk-ant-api03-abcdefghijklmnopqrstuvwxyz").starts_with(MASK));
        let pem = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXk\n-----END OPENSSH PRIVATE KEY-----";
        assert_eq!(masked(pem), MASK);
        let truncated_pem = "-----BEGIN RSA PRIVATE KEY-----\nMIIEpAIBAAKCAQEA123456\nabcdefgh";
        assert_eq!(masked(truncated_pem), MASK);
        assert!(masked("token eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U").contains(MASK));
    }

    #[test]
    fn counts_and_leaves_ordinary_text_alone() {
        let text =
            "error: connection refused on port 5432\nls -la /var/log\nThe password prompt appeared";
        let (out, n) = redact(text);
        assert_eq!(out, text);
        assert_eq!(n, 0);
        let (_, n) = redact("password=a1b2c3 token=zzzzzzzz");
        assert_eq!(n, 2);
    }
}
