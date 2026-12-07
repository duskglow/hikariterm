//! Masks likely secrets in terminal text before it is sent to an AI
//! provider. Pattern-based, so it errs toward masking: a false positive costs
//! a little context, a miss could leak a credential.

use std::sync::OnceLock;

use regex::{Captures, Regex};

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
            // PEM private keys, whole block.
            r(r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----", 0),
            // Provider and platform tokens with recognizable prefixes.
            r(r"\bsk-ant-[A-Za-z0-9_\-]{20,}", 0),
            r(r"\bsk-(?:proj-)?[A-Za-z0-9_\-]{20,}", 0),
            r(r"\bgh[pousr]_[A-Za-z0-9]{30,}\b", 0),
            r(r"\bgithub_pat_[A-Za-z0-9_]{30,}\b", 0),
            r(r"\bglpat-[A-Za-z0-9_\-]{20,}\b", 0),
            r(r"\bxox[abprs]-[A-Za-z0-9\-]{10,}", 0),
            r(r"\bAKIA[0-9A-Z]{16}\b", 0),
            r(r"\bAIza[0-9A-Za-z_\-]{35}\b", 0),
            // JSON Web Tokens.
            r(r"\beyJ[A-Za-z0-9_\-]{8,}\.eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}", 0),
            // Authorization headers.
            r(r"(?i)\b(?:bearer|basic|token)\s+([A-Za-z0-9._~+/\-]{16,}=*)", 1),
            // Credentials inside URLs: scheme://user:secret@host
            r(r"(?i)\b[a-z][a-z0-9+.\-]*://[^\s:/@]+:([^\s@/]+)@", 1),
            // key = value / key: value / KEY=value for secret-sounding names.
            r(
                r#"(?i)\b[A-Za-z0-9_.\-]*(?:password|passwd|pwd|secret|token|api[_\-]?key|access[_\-]?key|private[_\-]?key|client[_\-]?secret)[A-Za-z0-9_.\-]*["']?\s*[:=]\s*["']?([^\s"',;]{4,})"#,
                1,
            ),
            // Connection strings: Password=...;
            r(r"(?i)\b(?:password|pwd)\s*=\s*([^;\s]+)", 1),
        ]
    })
}

/// Returns the text with secrets masked, and how many were masked.
pub fn redact(text: &str) -> (String, usize) {
    let mut out = text.to_string();
    let mut count = 0;
    for rule in rules() {
        out = rule
            .re
            .replace_all(&out, |caps: &Captures| {
                let whole = caps.get(0).expect("match").as_str();
                match caps.get(rule.group) {
                    Some(m) if m.as_str() != MASK && !m.as_str().contains(MASK) => {
                        count += 1;
                        if rule.group == 0 {
                            MASK.to_string()
                        } else {
                            let start = m.start() - caps.get(0).expect("match").start();
                            format!("{}{MASK}{}", &whole[..start], &whole[start + m.len()..])
                        }
                    }
                    _ => whole.to_string(),
                }
            })
            .into_owned();
    }
    (out, count)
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
            masked("Authorization: Bearer abcdefghijklmnop1234"),
            "Authorization: Bearer [REDACTED]"
        );
        assert_eq!(
            masked("git clone https://me:s3cr3tpass@github.com/x/y"),
            "git clone https://me:[REDACTED]@github.com/x/y"
        );
        assert_eq!(
            masked("key AKIAIOSFODNN7EXAMPLE used"),
            "key [REDACTED] used"
        );
        assert_eq!(
            masked("Server=db;User Id=sa;Password=P@ss;"),
            "Server=db;User Id=sa;Password=[REDACTED];"
        );
        assert!(masked("ghp_abcdefghijklmnopqrstuvwxyz0123456789").contains(MASK));
        assert!(masked("sk-ant-api03-abcdefghijklmnopqrstuvwxyz").starts_with(MASK));
        let pem = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXk\n-----END OPENSSH PRIVATE KEY-----";
        assert_eq!(masked(pem), MASK);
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
