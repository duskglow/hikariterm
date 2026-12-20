use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

/// Asks the user things during a connection. Implemented by the app (dialogs)
/// and by tests. Returning `None` / `Reject` cancels the connection.
#[async_trait]
pub trait Prompter: Send + Sync {
    async fn host_key(&self, prompt: HostKeyPrompt) -> HostKeyDecision;
    async fn secret(&self, prompt: SecretPrompt) -> Option<SecretAnswer>;
    async fn keyboard_interactive(&self, prompt: KeyboardPrompt) -> Option<Vec<String>>;
    /// Progress text such as "Connecting to host:22…". Shown in the terminal.
    fn status(&self, message: &str);
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostKeyPrompt {
    /// e.g. "admin@web-01" or "jump host bastion"
    pub label: String,
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    /// SHA256 fingerprint, as OpenSSH prints it.
    pub fingerprint: String,
    pub status: HostKeyStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum HostKeyStatus {
    /// Never seen before.
    Unknown,
    /// A different key was recorded for this host: possibly an attack.
    Changed { file: String, line: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HostKeyDecision {
    /// Trust and record it in HikariTerm's known_hosts file.
    TrustAndSave,
    /// Trust for this connection only.
    TrustOnce,
    Reject,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SecretKind {
    Password,
    Passphrase,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretPrompt {
    pub kind: SecretKind,
    pub label: String,
    pub message: String,
    /// Shown after a failed attempt.
    pub retry: bool,
    /// Whether saving to the OS credential store is possible for this prompt
    /// (false for one-off quick-connect sessions).
    pub can_remember: bool,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretAnswer {
    pub value: String,
    /// Save to the OS credential store once it has worked.
    pub remember: bool,
}

impl std::fmt::Debug for SecretAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretAnswer")
            .field("value", &"<redacted>")
            .field("remember", &self.remember)
            .finish()
    }
}

impl Drop for SecretAnswer {
    fn drop(&mut self) {
        self.value.zeroize();
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyboardPrompt {
    pub label: String,
    pub name: String,
    pub instructions: String,
    pub prompts: Vec<KeyboardPromptField>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyboardPromptField {
    pub prompt: String,
    /// False for secrets such as passwords and one-time codes.
    pub echo: bool,
}
