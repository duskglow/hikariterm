//! Connecting and authenticating, including through jump hosts.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use russh::client::{self, AuthResult, Handle, Handler, KeyboardInteractiveAuthResponse};
use russh::keys::agent::client::AgentClient;
use russh::keys::agent::AgentIdentity;
use russh::keys::ssh_key::{HashAlg, PublicKey};
use russh::keys::{PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{MethodKind, MethodSet};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::keys::{self, LoadError};
use crate::known_hosts::{self, Verdict};
use crate::prompt::*;
use crate::{secrets, SshError};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_PROMPT_ATTEMPTS: usize = 3;

/// Everything needed to reach one SSH server.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshTarget {
    /// Shown in prompts and messages, e.g. "admin@web-01".
    pub label: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    /// Private key file to try, if any.
    #[serde(default)]
    pub key_path: Option<PathBuf>,
    /// Key manager id, used to find a saved passphrase.
    #[serde(default)]
    pub key_id: Option<String>,
    /// Try keys from the running SSH agent (Windows OpenSSH agent or Pageant).
    #[serde(default = "default_true")]
    pub use_agent: bool,
    /// Saved session id, used to find a saved password.
    #[serde(default)]
    pub secret_id: Option<String>,
    /// Seconds between keepalive messages; 0 turns them off.
    #[serde(default)]
    pub keepalive_secs: u32,
    /// Server to tunnel through (ProxyJump). May itself have a jump host.
    #[serde(default)]
    pub jump: Option<Box<SshTarget>>,
}

fn default_true() -> bool {
    true
}

pub struct ConnectContext {
    /// HikariTerm's own known_hosts file.
    pub known_hosts: PathBuf,
    /// Also trust keys in this file (normally `~/.ssh/known_hosts`); read only.
    pub extra_known_hosts: Option<PathBuf>,
    pub prompter: Arc<dyn Prompter>,
}

/// An authenticated connection. Holds its jump host connection open.
pub struct SshConnection {
    pub handle: Handle<Client>,
    _jump: Option<Box<SshConnection>>,
}

/// russh event handler: only host key verification needs custom behavior.
pub struct Client {
    label: String,
    host: String,
    port: u16,
    known_hosts: PathBuf,
    extra_known_hosts: Option<PathBuf>,
    prompter: Arc<dyn Prompter>,
    rejected: Arc<AtomicBool>,
}

impl Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key = match server_key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            PublicKeyOrCertificate::Certificate(cert) => {
                PublicKey::new(cert.public_key().clone(), "")
            }
        };
        let verdict = known_hosts::check(
            &self.known_hosts,
            self.extra_known_hosts.as_deref(),
            &self.host,
            self.port,
            &key,
        );
        let status = match verdict {
            Verdict::Trusted => return Ok(true),
            Verdict::Unknown => HostKeyStatus::Unknown,
            Verdict::Changed { file, line } => HostKeyStatus::Changed {
                file: file.display().to_string(),
                line,
            },
        };
        let decision = self
            .prompter
            .host_key(HostKeyPrompt {
                label: self.label.clone(),
                host: self.host.clone(),
                port: self.port,
                algorithm: key.algorithm().as_str().to_string(),
                fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
                status,
            })
            .await;
        match decision {
            HostKeyDecision::TrustAndSave => {
                if let Err(e) =
                    known_hosts::remember(&self.known_hosts, &self.host, self.port, &key)
                {
                    self.prompter
                        .status(&format!("Could not save the host key: {e}"));
                }
                Ok(true)
            }
            HostKeyDecision::TrustOnce => Ok(true),
            HostKeyDecision::Reject => {
                self.rejected.store(true, Ordering::Relaxed);
                Ok(false)
            }
        }
    }
}

/// Connects (through any jump hosts) and authenticates.
pub async fn connect(target: &SshTarget, ctx: &ConnectContext) -> Result<SshConnection, SshError> {
    Box::pin(connect_inner(target, ctx)).await
}

async fn connect_inner(t: &SshTarget, ctx: &ConnectContext) -> Result<SshConnection, SshError> {
    let config = Arc::new(client::Config {
        keepalive_interval: (t.keepalive_secs > 0)
            .then(|| Duration::from_secs(t.keepalive_secs.into())),
        keepalive_max: 3,
        inactivity_timeout: None,
        nodelay: true,
        ..Default::default()
    });
    let rejected = Arc::new(AtomicBool::new(false));
    let handler = Client {
        label: t.label.clone(),
        host: t.host.clone(),
        port: t.port,
        known_hosts: ctx.known_hosts.clone(),
        extra_known_hosts: ctx.extra_known_hosts.clone(),
        prompter: ctx.prompter.clone(),
        rejected: rejected.clone(),
    };
    let target_name = format!("{}:{}", t.host, t.port);

    let (result, jump) = match &t.jump {
        Some(j) => {
            let jump = connect(j, ctx).await?;
            ctx.prompter.status(&format!(
                "Opening a tunnel through {} to {target_name}…",
                j.label
            ));
            let channel = jump
                .handle
                .channel_open_direct_tcpip(t.host.clone(), t.port.into(), "127.0.0.1", 0)
                .await
                .map_err(|e| SshError::Connect {
                    target: target_name.clone(),
                    reason: format!("the jump host could not open a tunnel ({e})"),
                })?;
            let r = tokio::time::timeout(
                CONNECT_TIMEOUT,
                client::connect_stream(config, channel.into_stream(), handler),
            )
            .await
            .map_err(|_| SshError::Timeout(target_name.clone()))?;
            (r, Some(Box::new(jump)))
        }
        None => {
            ctx.prompter
                .status(&format!("Connecting to {target_name}…"));
            let r = tokio::time::timeout(
                CONNECT_TIMEOUT,
                client::connect(config, (t.host.as_str(), t.port), handler),
            )
            .await
            .map_err(|_| SshError::Timeout(target_name.clone()))?;
            (r, None)
        }
    };

    let mut handle = result.map_err(|e| {
        if rejected.load(Ordering::Relaxed) {
            SshError::HostKeyRejected(target_name.clone())
        } else {
            SshError::Connect {
                target: target_name.clone(),
                reason: e.to_string(),
            }
        }
    })?;

    ctx.prompter
        .status(&format!("Authenticating as {}…", t.user));
    authenticate(&mut handle, t, ctx).await?;
    Ok(SshConnection {
        handle,
        _jump: jump,
    })
}

/// Tracks which methods the server still accepts.
struct Methods(Option<MethodSet>);

impl Methods {
    fn allows(&self, m: MethodKind) -> bool {
        self.0.as_ref().is_none_or(|s| s.contains(&m))
    }

    /// Returns true on success; records the remaining methods on failure.
    fn update(&mut self, r: AuthResult) -> bool {
        match r {
            AuthResult::Success => true,
            AuthResult::Failure {
                remaining_methods, ..
            } => {
                self.0 = Some(remaining_methods);
                false
            }
        }
    }
}

/// Tries, in order: the configured key file, agent keys, a saved password,
/// keyboard-interactive, then asking for a password.
async fn authenticate(
    handle: &mut Handle<Client>,
    t: &SshTarget,
    ctx: &ConnectContext,
) -> Result<(), SshError> {
    let user = t.user.as_str();
    let mut methods = Methods(None);
    if methods.update(handle.authenticate_none(user).await?) {
        return Ok(());
    }

    if methods.allows(MethodKind::PublicKey) {
        if let Some(path) = &t.key_path {
            if try_key_file(handle, t, path, ctx, &mut methods).await? {
                return Ok(());
            }
        }
        if t.use_agent && try_agent(handle, user, &mut methods).await? {
            return Ok(());
        }
    }

    let password_id = t.secret_id.as_deref().map(secrets::password_id);
    let saved = password_id.as_deref().and_then(secrets::get);
    if let Some(pw) = &saved {
        if methods.allows(MethodKind::Password)
            && methods.update(handle.authenticate_password(user, pw).await?)
        {
            return Ok(());
        }
    }

    if methods.allows(MethodKind::KeyboardInteractive)
        && try_keyboard_interactive(
            handle,
            t,
            ctx,
            saved.as_deref(),
            password_id.as_deref(),
            &mut methods,
        )
        .await?
    {
        return Ok(());
    }

    if methods.allows(MethodKind::Password) {
        for attempt in 0..MAX_PROMPT_ATTEMPTS {
            let answer = ctx
                .prompter
                .secret(SecretPrompt {
                    kind: SecretKind::Password,
                    label: t.label.clone(),
                    message: format!("Password for {}@{}", t.user, t.host),
                    retry: attempt > 0 || saved.is_some(),
                })
                .await
                .ok_or(SshError::Cancelled)?;
            // Servers do not always repeat "password" in the remaining
            // methods after a failure, so keep trying until the attempts run out.
            if methods.update(handle.authenticate_password(user, &answer.value).await?) {
                remember_password(password_id.as_deref(), &answer);
                return Ok(());
            }
        }
    }

    Err(SshError::AuthFailed(t.label.clone()))
}

fn remember_password(password_id: Option<&str>, answer: &SecretAnswer) {
    if let (Some(id), true) = (password_id, answer.remember) {
        let _ = secrets::set(id, &answer.value);
    }
}

async fn try_key_file(
    handle: &mut Handle<Client>,
    t: &SshTarget,
    path: &std::path::Path,
    ctx: &ConnectContext,
    methods: &mut Methods,
) -> Result<bool, SshError> {
    let passphrase_id = t.key_id.as_deref().map(secrets::passphrase_id);
    let key = match keys::load(path, None) {
        Ok(k) => k,
        Err(LoadError::Other(e)) => {
            ctx.prompter
                .status(&format!("Skipping key {}: {e}", path.display()));
            return Ok(false);
        }
        Err(LoadError::NeedsPassphrase) => {
            let saved = passphrase_id.as_deref().and_then(secrets::get);
            match saved.as_deref().map(|p| keys::load(path, Some(p))) {
                Some(Ok(k)) => k,
                _ => {
                    let mut loaded = None;
                    for attempt in 0..MAX_PROMPT_ATTEMPTS {
                        let answer = ctx
                            .prompter
                            .secret(SecretPrompt {
                                kind: SecretKind::Passphrase,
                                label: t.label.clone(),
                                message: format!("Passphrase for key {}", path.display()),
                                retry: attempt > 0 || saved.is_some(),
                            })
                            .await
                            .ok_or(SshError::Cancelled)?;
                        match keys::load(path, Some(&answer.value)) {
                            Ok(k) => {
                                if let (Some(id), true) = (&passphrase_id, answer.remember) {
                                    let _ = secrets::set(id, &answer.value);
                                }
                                loaded = Some(k);
                                break;
                            }
                            Err(LoadError::NeedsPassphrase) => continue,
                            Err(LoadError::Other(e)) => return Err(SshError::Key(e)),
                        }
                    }
                    match loaded {
                        Some(k) => k,
                        None => return Ok(false),
                    }
                }
            }
        }
    };
    let hash = handle.best_supported_rsa_hash().await?.flatten();
    let result = handle
        .authenticate_publickey(&t.user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
        .await?;
    Ok(methods.update(result))
}

async fn try_agent(
    handle: &mut Handle<Client>,
    user: &str,
    methods: &mut Methods,
) -> Result<bool, SshError> {
    #[cfg(windows)]
    {
        if let Ok(agent) = AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await {
            if agent_auth(handle, user, agent, methods).await? {
                return Ok(true);
            }
        }
        if let Ok(agent) = AgentClient::connect_pageant().await {
            if agent_auth(handle, user, agent, methods).await? {
                return Ok(true);
            }
        }
    }
    #[cfg(unix)]
    {
        if let Ok(agent) = AgentClient::connect_env().await {
            if agent_auth(handle, user, agent, methods).await? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

async fn agent_auth<S>(
    handle: &mut Handle<Client>,
    user: &str,
    mut agent: AgentClient<S>,
    methods: &mut Methods,
) -> Result<bool, SshError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let Ok(identities) = agent.request_identities().await else {
        return Ok(false);
    };
    let hash = handle.best_supported_rsa_hash().await?.flatten();
    for identity in identities {
        let AgentIdentity::PublicKey { key, .. } = identity else {
            continue;
        };
        let Ok(result) = handle
            .authenticate_publickey_with(user, key, hash, &mut agent)
            .await
        else {
            continue;
        };
        if methods.update(result) {
            return Ok(true);
        }
        if !methods.allows(MethodKind::PublicKey) {
            return Ok(false);
        }
    }
    Ok(false)
}

/// Keyboard-interactive. A lone hidden "Password:" prompt is answered from
/// the saved password, or asked as a normal password (so it can be saved).
async fn try_keyboard_interactive(
    handle: &mut Handle<Client>,
    t: &SshTarget,
    ctx: &ConnectContext,
    saved: Option<&str>,
    password_id: Option<&str>,
    methods: &mut Methods,
) -> Result<bool, SshError> {
    let mut response = handle
        .authenticate_keyboard_interactive_start(&t.user, None::<String>)
        .await?;
    let mut saved_used = false;
    let mut to_remember: Option<SecretAnswer> = None;
    let mut rounds = 0;
    loop {
        match response {
            KeyboardInteractiveAuthResponse::Success => {
                if let Some(a) = &to_remember {
                    remember_password(password_id, a);
                }
                return Ok(true);
            }
            KeyboardInteractiveAuthResponse::Failure {
                remaining_methods, ..
            } => {
                methods.0 = Some(remaining_methods);
                return Ok(false);
            }
            KeyboardInteractiveAuthResponse::InfoRequest {
                name,
                instructions,
                prompts,
            } => {
                rounds += 1;
                if rounds > 10 {
                    return Ok(false);
                }
                let is_password = prompts.len() == 1
                    && !prompts[0].echo
                    && prompts[0].prompt.to_lowercase().contains("password");
                let answers = if prompts.is_empty() {
                    Vec::new()
                } else if is_password && saved.is_some() && !saved_used {
                    saved_used = true;
                    vec![saved.unwrap_or_default().to_string()]
                } else if is_password {
                    let answer = ctx
                        .prompter
                        .secret(SecretPrompt {
                            kind: SecretKind::Password,
                            label: t.label.clone(),
                            message: prompts[0].prompt.trim().to_string(),
                            retry: saved_used || to_remember.is_some(),
                        })
                        .await
                        .ok_or(SshError::Cancelled)?;
                    let value = answer.value.clone();
                    to_remember = Some(answer);
                    vec![value]
                } else {
                    ctx.prompter
                        .keyboard_interactive(KeyboardPrompt {
                            label: t.label.clone(),
                            name,
                            instructions,
                            prompts: prompts
                                .iter()
                                .map(|p| KeyboardPromptField {
                                    prompt: p.prompt.clone(),
                                    echo: p.echo,
                                })
                                .collect(),
                        })
                        .await
                        .ok_or(SshError::Cancelled)?
                };
                response = handle
                    .authenticate_keyboard_interactive_respond(answers)
                    .await?;
            }
        }
    }
}
