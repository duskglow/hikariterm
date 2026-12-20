// Mirrors crates/hikari-config/src/model.rs. Field names are snake_case
// because the same structures are written to the TOML files.

export interface TerminalSettings {
  font_family?: string;
  font_size?: number;
  font_weight?: string;
  font_weight_bold?: string;
  line_height?: number;
  letter_spacing?: number;
  cursor_style?: "block" | "underline" | "bar";
  cursor_blink?: boolean;
  scrollback?: number;
  color_scheme?: string;
  bell?: "none" | "visual" | "sound";
  copy_on_select?: boolean;
  right_click?: "copy-paste" | "paste" | "none";
  word_separators?: string;
  padding?: number;
  bold_is_bright?: boolean;
  minimum_contrast_ratio?: number;
}

export type TerminalKey = keyof TerminalSettings;
export type ResolvedTerminal = Required<TerminalSettings>;

export interface General {
  theme: "system" | "light" | "dark";
  default_profile: string;
  open_on_startup: boolean;
  show_sidebar: boolean;
  sidebar_width: number;
  check_updates: boolean;
}

export interface EnvVar {
  name: string;
  value: string;
}

export interface CustomProfile {
  id: string;
  name: string;
  command: string;
  args: string[];
  cwd?: string;
  env: EnvVar[];
}

export interface ColorScheme {
  name: string;
  foreground: string;
  background: string;
  cursor: string;
  selection_background: string;
  black: string;
  red: string;
  green: string;
  yellow: string;
  blue: string;
  magenta: string;
  cyan: string;
  white: string;
  bright_black: string;
  bright_red: string;
  bright_green: string;
  bright_yellow: string;
  bright_blue: string;
  bright_magenta: string;
  bright_cyan: string;
  bright_white: string;
}

export interface Config {
  general: General;
  terminal: TerminalSettings;
  profiles: CustomProfile[];
  hidden_profiles: string[];
  color_schemes: ColorScheme[];
  keys: SshKey[];
  ai: AiSettings;
  mcp: McpSettings;
}

/** The MCP server for Claude and other MCP clients (src-tauri/src/mcp.rs). */
export interface McpSettings {
  enabled: boolean;
  allow_write: boolean;
  redact: boolean;
  read_minutes: number;
  write_minutes: number;
  http_enabled: boolean;
  http_port: number;
}

export type AiProviderKind = "anthropic" | "openai" | "ollama";

export interface AiProvider {
  id: string;
  name: string;
  kind: AiProviderKind;
  /** Empty for the provider's usual address. */
  base_url: string;
  model: string;
  /** Claude only. Unset uses the model's default. */
  effort?: "low" | "medium" | "high" | "xhigh" | "max";
  max_tokens?: number;
  /** Affirmative opt-in to allow unencrypted http:// for a non-loopback address. */
  allow_insecure_http?: boolean;
}

export interface AiPreset {
  id: string;
  name: string;
  prompt: string;
}

export interface AiSettings {
  providers: AiProvider[];
  default_provider: string;
  redact: boolean;
  redact_local: boolean;
  context_lines: number;
  include_hostname: boolean;
  presets: AiPreset[];
}

/** An SSH key in the key manager (public information only). */
export interface SshKey {
  id: string;
  name: string;
  path: string;
  /** HikariTerm owns the file (generated or copied) and deletes it with the key. */
  managed: boolean;
  algorithm: string;
  fingerprint: string;
  public_key: string;
  encrypted: boolean;
}

export interface Folder {
  id: string;
  name: string;
  parent?: string;
  terminal: TerminalSettings;
}

export type LocalConnection = { type: "local"; profile: string; cwd?: string };

export type SshConnection = {
  type: "ssh";
  host: string;
  port: number;
  user: string;
  /** Key manager id of the key to try first. */
  key?: string;
  /** Also try keys from the SSH agent / Pageant. */
  agent: boolean;
  /** Saved session id of a jump host. */
  jump?: string;
  /** Seconds between keepalives; 0 disables them. */
  keepalive: number;
  /** TERM sent to the server; defaults to xterm-256color. */
  term?: string;
};

export type Connection = LocalConnection | SshConnection;

export interface SavedSession {
  id: string;
  name: string;
  folder?: string;
  connection: Connection;
  terminal: TerminalSettings;
  /** AI provider id for this session; unset uses the default. */
  ai_provider?: string;
}

export interface SessionTree {
  folders: Folder[];
  sessions: SavedSession[];
}

export interface DetectedShell {
  id: string;
  name: string;
  command: string;
  args: string[];
  cwd?: string | null;
  env: [string, string][];
  icon?: string | null;
}

export interface SettingsSnapshot {
  config: Config;
  tree: SessionTree;
  detectedShells: DetectedShell[];
  warnings: string[];
  configDir: string | null;
}

/** A shell profile as shown in the UI: detected or custom, possibly hidden. */
export interface Profile {
  id: string;
  name: string;
  command: string;
  args: string[];
  source: "detected" | "custom";
  hidden: boolean;
  icon?: string | null;
}
