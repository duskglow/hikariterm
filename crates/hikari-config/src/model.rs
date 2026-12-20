use serde::{Deserialize, Serialize};

/// Contents of `config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    /// Global terminal settings, layered over the built-in defaults.
    pub terminal: TerminalSettings,
    /// User-defined shell profiles, shown alongside the detected ones.
    pub profiles: Vec<CustomProfile>,
    /// Ids of detected profiles the user has hidden.
    pub hidden_profiles: Vec<String>,
    /// Imported or user-made color schemes. Built-in schemes live in the UI.
    pub color_schemes: Vec<ColorScheme>,
    /// SSH keys known to the key manager.
    pub keys: Vec<SshKey>,
    pub ai: AiSettings,
    pub mcp: McpSettings,
}

/// The MCP server that lets Claude and other MCP clients look at sessions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpSettings {
    /// Listen on the local endpoint (named pipe / Unix socket) for the bridge.
    pub enabled: bool,
    /// Let clients type into sessions (each input is still confirmed).
    pub allow_write: bool,
    /// Mask likely secrets in text returned to clients.
    pub redact: bool,
    /// How long "Allow for a while" lasts for reading.
    pub read_minutes: u32,
    /// How long "Allow for a while" lasts for typing.
    pub write_minutes: u32,
    /// Also serve streamable HTTP on 127.0.0.1 (token required).
    pub http_enabled: bool,
    pub http_port: u16,
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            allow_write: false,
            redact: true,
            read_minutes: 15,
            write_minutes: 10,
            http_enabled: false,
            http_port: 47821,
        }
    }
}

/// The AI assistant. API keys are kept in the OS credential store.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    pub providers: Vec<AiProvider>,
    /// Provider id used unless a saved session picks another.
    pub default_provider: String,
    /// Mask likely secrets before sending text to a provider off this machine.
    pub redact: bool,
    /// Also mask secrets for providers on this machine (Ollama, LM Studio).
    pub redact_local: bool,
    /// Lines of recent output sent along with a selection.
    pub context_lines: u32,
    /// Tell the model the SSH host name (otherwise just "an SSH server").
    pub include_hostname: bool,
    /// User-defined quick questions, shown after the built-in ones.
    pub presets: Vec<AiPreset>,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            providers: Vec::new(),
            default_provider: String::new(),
            redact: true,
            redact_local: false,
            context_lines: 40,
            include_hostname: false,
            presets: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiProvider {
    pub id: String,
    pub name: String,
    /// "anthropic", "openai" (any OpenAI-compatible server) or "ollama".
    pub kind: String,
    /// Empty for the provider's usual address.
    pub base_url: String,
    pub model: String,
    /// Claude only: low, medium, high, xhigh or max. Empty = model default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    /// Affirmative opt-in to allow unencrypted `http://` for a non-loopback
    /// address (e.g. a LAN llama.cpp or Ollama server without TLS).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_insecure_http: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiPreset {
    pub id: String,
    pub name: String,
    pub prompt: String,
}

/// An SSH private key in the key manager. Only public information is stored
/// here; the private key stays in its file and any passphrase in the keyring.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SshKey {
    pub id: String,
    pub name: String,
    /// Path of the private key file.
    pub path: String,
    /// True when HikariTerm owns the file (generated or imported by copy) and
    /// may delete it; false for keys linked in place, such as ~/.ssh/id_ed25519.
    pub managed: bool,
    pub algorithm: String,
    pub fingerprint: String,
    /// OpenSSH public key line, ready for authorized_keys.
    pub public_key: String,
    pub encrypted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// "system", "light" or "dark".
    pub theme: String,
    /// Profile opened on startup and by the new-tab button. Empty means the
    /// first detected profile.
    pub default_profile: String,
    /// Open the default profile when the app starts.
    pub open_on_startup: bool,
    pub show_sidebar: bool,
    pub sidebar_width: u32,
    /// Look for a new version shortly after startup (release builds only).
    pub check_updates: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            default_profile: String::new(),
            open_on_startup: true,
            show_sidebar: true,
            sidebar_width: 260,
            check_updates: true,
        }
    }
}

/// Terminal options. Every field is optional because each layer only stores
/// what it overrides; the UI holds the built-in defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    /// CSS weight such as "normal", "bold" or "100".."900".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_weight_bold: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f32>,
    /// "block", "underline" or "bar".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor_blink: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scrollback: Option<u32>,
    /// Color scheme name, or "system" to follow the app's light/dark theme.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_scheme: Option<String>,
    /// "none", "visual" or "sound".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bell: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy_on_select: Option<bool>,
    /// "copy-paste" (copy if selected, else paste), "paste" or "none".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_click: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub word_separators: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold_is_bright: Option<bool>,
    /// 1 disables; 4.5 is the WCAG AA contrast ratio.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum_contrast_ratio: Option<f32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomProfile {
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    pub env: Vec<EnvVar>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EnvVar {
    pub name: String,
    pub value: String,
}

/// Colors as CSS hex strings. Field names follow xterm.js's `ITheme`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorScheme {
    pub name: String,
    pub foreground: String,
    pub background: String,
    pub cursor: String,
    pub selection_background: String,
    pub black: String,
    pub red: String,
    pub green: String,
    pub yellow: String,
    pub blue: String,
    pub magenta: String,
    pub cyan: String,
    pub white: String,
    pub bright_black: String,
    pub bright_red: String,
    pub bright_green: String,
    pub bright_yellow: String,
    pub bright_blue: String,
    pub bright_magenta: String,
    pub bright_cyan: String,
    pub bright_white: String,
}

/// Contents of `sessions.toml`: the saved-session tree.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionTree {
    pub folders: Vec<Folder>,
    pub sessions: Vec<SavedSession>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folder {
    pub id: String,
    pub name: String,
    /// Parent folder id; `None` for top level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub terminal: TerminalSettings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedSession {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub connection: Connection,
    pub terminal: TerminalSettings,
    /// AI provider id for this session; `None` uses the default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_provider: Option<String>,
}

impl Default for SavedSession {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            folder: None,
            connection: Connection::Local {
                profile: String::new(),
                cwd: None,
            },
            terminal: TerminalSettings::default(),
            ai_provider: None,
        }
    }
}

/// How a saved session connects. A serial variant arrives in a later
/// milestone; unknown kinds fail to parse rather than being silently lost.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Connection {
    Local {
        /// Shell profile id (detected or custom).
        profile: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
    },
    Ssh {
        host: String,
        #[serde(default = "default_ssh_port")]
        port: u16,
        user: String,
        /// Key manager id of the key to try first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        /// Also try keys from the SSH agent / Pageant.
        #[serde(default = "default_true")]
        agent: bool,
        /// Saved session id of a jump host (ProxyJump).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        jump: Option<String>,
        /// Seconds between keepalives; 0 disables them.
        #[serde(default = "default_keepalive")]
        keepalive: u32,
        /// TERM value sent to the server.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        term: Option<String>,
    },
}

fn default_ssh_port() -> u16 {
    22
}

fn default_true() -> bool {
    true
}

fn default_keepalive() -> u32 {
    30
}

/// New random id for folders, sessions and profiles.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}
