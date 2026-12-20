// Typed wrappers around the Tauri commands in src-tauri/src.
import { Channel, invoke } from "@tauri-apps/api/core";
import type { TargetSpec } from "./config/ssh";
import type { AiProvider, Config, SessionTree, SettingsSnapshot, SshKey } from "./config/types";

export interface Capabilities {
  resize: boolean;
  fileTransfer: boolean;
  x11Forwarding: boolean;
}

export interface SessionInfo {
  id: number;
  kind: string;
  title: string;
  alive: boolean;
  capabilities: Capabilities;
}

export type SessionEvent =
  { type: "data"; data: string } | { type: "exit"; code: number | null } | { type: "error"; message: string };

export interface LocalSessionRequest {
  profileId: string;
  cwd?: string;
  title?: string;
  scrollback?: number;
  cols: number;
  rows: number;
}

export interface SshSessionRequest {
  target: TargetSpec;
  title: string;
  scrollback?: number;
  term?: string;
  cols: number;
  rows: number;
}

export type KeyType = "ed25519" | "ecdsa-p256" | "rsa-3072" | "rsa-4096";

export interface KnownHost {
  hosts: string;
  host: string;
  port: number;
  algorithm: string;
  fingerprint: string;
}

export interface SshPaths {
  keysDir: string;
  knownHosts: string;
  opensshDir: string | null;
}

/** Error text from `import_key` when the key needs its passphrase. */
export const NEEDS_PASSPHRASE = "needs-passphrase";

export interface AiChatMessage {
  role: "user" | "assistant";
  content: string;
}

/** Streamed events for one assistant answer (src-tauri/src/ai.rs). */
export type AiEvent =
  | { type: "started"; provider: string; model: string; local: boolean }
  | { type: "redacted"; count: number }
  | { type: "model"; model: string }
  | { type: "thinking" }
  | { type: "text"; text: string }
  | { type: "fallback"; from: string; to: string }
  | { type: "refusal"; category: string | null; explanation: string | null }
  | { type: "done"; stopReason: string | null; inputTokens: number | null; outputTokens: number | null }
  | { type: "error"; message: string }
  | { type: "cancelled" };

export interface RemoteEntry {
  name: string;
  path: string;
  kind: "file" | "dir" | "symlink" | "other";
  size: number;
  /** Unix seconds. */
  modified: number | null;
  permissions: string | null;
}

/** What to do when the destination already has an item with the same name. */
export type Conflict = "overwrite" | "rename" | "skip";

export interface TransferEvent {
  id: number;
  sessionId: number;
  direction: "upload" | "download";
  name: string;
  source: string;
  destination: string;
  state: "queued" | "running" | "done" | "skipped" | "failed" | "cancelled";
  bytes: number;
  total: number;
  filesDone: number;
  filesTotal: number;
  skipped: number;
  error: string | null;
  result: string | null;
}

const withChannel = (onEvent: (e: SessionEvent) => void) => {
  const channel = new Channel<SessionEvent>();
  channel.onmessage = onEvent;
  return channel;
};

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  latestReleaseNotes: () => invoke<ReleaseNotes | null>("latest_release_notes"),
  getSettings: () => invoke<SettingsSnapshot>("get_settings"),
  saveConfig: (config: Config) => invoke<void>("save_config", { config }),
  saveSessionTree: (tree: SessionTree) => invoke<void>("save_session_tree", { tree }),
  listMonospaceFonts: () => invoke<string[]>("list_monospace_fonts"),

  openLocalSession: (request: LocalSessionRequest, onEvent: (e: SessionEvent) => void) =>
    invoke<SessionInfo>("open_local_session", { request, onEvent: withChannel(onEvent) }),
  openSshSession: (request: SshSessionRequest, onEvent: (e: SessionEvent) => void) =>
    invoke<SessionInfo>("open_ssh_session", { request, onEvent: withChannel(onEvent) }),
  writeSession: (id: number, data: string) => invoke<void>("write_session", { id, data }),
  resizeSession: (id: number, cols: number, rows: number) =>
    invoke<void>("resize_session", { id, cols, rows }),
  closeSession: (id: number) => invoke<void>("close_session", { id }),
  listSessions: () => invoke<SessionInfo[]>("list_sessions"),
  sessionTail: (id: number, lines: number) => invoke<string[]>("session_tail", { id, lines }),

  // Connection prompts (host keys, passwords, keyboard-interactive).
  answerPrompt: (id: number, answer: unknown) => invoke<void>("answer_prompt", { id, answer }),

  // Key manager.
  generateKey: (request: {
    name: string;
    keyType: KeyType;
    comment: string;
    passphrase?: string;
    rememberPassphrase: boolean;
  }) => invoke<SshKey>("generate_key", { request }),
  importKey: (request: {
    path: string;
    name: string;
    copy: boolean;
    passphrase?: string;
    rememberPassphrase: boolean;
  }) => invoke<SshKey>("import_key", { request }),
  deleteKey: (id: string) => invoke<void>("delete_key", { id }),
  keyPassphraseSaved: (id: string) => invoke<boolean>("key_passphrase_saved", { id }),
  forgetKeyPassphrase: (id: string) => invoke<void>("forget_key_passphrase", { id }),
  installPublicKey: (target: TargetSpec, keyId: string) =>
    invoke<string>("install_public_key", { target, keyId }),

  // Known hosts.
  listKnownHosts: () => invoke<KnownHost[]>("list_known_hosts"),
  removeKnownHost: (host: string, port: number, algorithm?: string) =>
    invoke<number>("remove_known_host", { host, port, algorithm: algorithm ?? null }),

  // Saved passwords (OS credential store).
  passwordSaved: (sessionId: string) => invoke<boolean>("password_saved", { sessionId }),
  savePassword: (sessionId: string, password: string) =>
    invoke<void>("save_password", { sessionId, password }),
  forgetPassword: (sessionId: string) => invoke<void>("forget_password", { sessionId }),
  sshPaths: () => invoke<SshPaths>("ssh_paths"),

  // SFTP.
  sftpHome: (sessionId: number) => invoke<string>("sftp_home", { sessionId }),
  sftpList: (sessionId: number, path: string) => invoke<RemoteEntry[]>("sftp_list", { sessionId, path }),
  sftpExisting: (sessionId: number, dir: string, names: string[]) =>
    invoke<string[]>("sftp_existing", { sessionId, dir, names }),
  localExisting: (dir: string, names: string[]) => invoke<string[]>("local_existing", { dir, names }),
  sftpMkdir: (sessionId: number, path: string) => invoke<void>("sftp_mkdir", { sessionId, path }),
  sftpRename: (sessionId: number, from: string, to: string) =>
    invoke<void>("sftp_rename", { sessionId, from, to }),
  sftpDelete: (sessionId: number, path: string) => invoke<void>("sftp_delete", { sessionId, path }),
  downloadsDir: () => invoke<string | null>("downloads_dir"),
  startUpload: (sessionId: number, localPaths: string[], remoteDir: string, conflict: Conflict) =>
    invoke<number[]>("start_upload", { sessionId, localPaths, remoteDir, conflict }),
  startDownload: (sessionId: number, remotePaths: string[], localDir: string, conflict: Conflict) =>
    invoke<number[]>("start_download", { sessionId, remotePaths, localDir, conflict }),
  cancelTransfer: (id: number) => invoke<void>("cancel_transfer", { id }),

  // AI assistant.
  /** `help`: a question about HikariTerm itself, answered from the user guide. */
  aiAsk: (
    request: { providerId?: string; messages: AiChatMessage[]; help?: boolean },
    onEvent: (e: AiEvent) => void,
  ) => {
    const channel = new Channel<AiEvent>();
    channel.onmessage = onEvent;
    return invoke<number>("ai_ask", { request, onEvent: channel });
  },
  aiCancel: (id: number) => invoke<void>("ai_cancel", { id }),
  aiListModels: (provider: AiProvider) => invoke<string[]>("ai_list_models", { provider }),
  aiKeySaved: (providerId: string) => invoke<boolean>("ai_key_saved", { providerId }),
  aiSaveKey: (providerId: string, key: string) => invoke<void>("ai_save_key", { providerId, key }),
  aiForgetKey: (providerId: string) => invoke<void>("ai_forget_key", { providerId }),

  mcpStatus: () => invoke<McpStatus>("mcp_status"),
  /** Restarts the MCP server to match saved settings. */
  mcpApply: () => invoke<void>("mcp_apply"),
  mcpHttpToken: () => invoke<string>("mcp_http_token"),
  mcpRegenerateToken: () => invoke<string>("mcp_regenerate_token"),
  /** Withdraws grants for one session, or all grants and connections. */
  mcpRevoke: (sessionId?: number) => invoke<void>("mcp_revoke", { sessionId: sessionId ?? null }),
  mcpAudit: (limit: number) => invoke<McpAuditEntry[]>("mcp_audit", { limit }),
};

// ------------------------------------------------------------------- MCP
// Mirrors src-tauri/src/mcp.rs.

export interface McpClient {
  connection: number;
  name: string;
  version: string;
  transport: "local" | "http";
}

export interface McpSnapshot {
  connections: McpClient[];
  /** [session id, seconds left] for sessions with an active grant. */
  reading: [number, number][];
  writing: [number, number][];
}

export interface McpStatus {
  enabled: boolean;
  endpoint: string;
  localError: string | null;
  httpEnabled: boolean;
  httpUrl: string | null;
  httpError: string | null;
  bridgePath: string;
  bridgeFound: boolean;
  snapshot: McpSnapshot;
  auditFile: string;
}

export interface AppInfo {
  version: string;
  /** Whether this build can check for updates (release builds only). */
  updater: boolean;
  /** Built without the updater (for a distribution), so a package manager handles updates. */
  managedExternally: boolean;
  /** Who packaged it, when the build was given a name (`HIKARITERM_PACKAGED_BY`). */
  packagedBy: string | null;
  os: string;
  arch: string;
}

export interface ReleaseNotes {
  version: string;
  notes: string;
  pubDate: string | null;
}

export interface McpAuditEntry {
  time: number;
  client: string;
  connection: number;
  action: string;
  session: string | null;
  outcome: string;
  detail: string | null;
}
