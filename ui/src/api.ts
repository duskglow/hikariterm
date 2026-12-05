// Typed wrappers around the Tauri commands in src-tauri/src.
import { Channel, invoke } from "@tauri-apps/api/core";
import type { Config, SessionTree, SettingsSnapshot } from "./config/types";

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

export const api = {
  getSettings: () => invoke<SettingsSnapshot>("get_settings"),
  saveConfig: (config: Config) => invoke<void>("save_config", { config }),
  saveSessionTree: (tree: SessionTree) => invoke<void>("save_session_tree", { tree }),
  listMonospaceFonts: () => invoke<string[]>("list_monospace_fonts"),

  openLocalSession: (request: LocalSessionRequest, onEvent: (e: SessionEvent) => void) => {
    const channel = new Channel<SessionEvent>();
    channel.onmessage = onEvent;
    return invoke<SessionInfo>("open_local_session", { request, onEvent: channel });
  },
  writeSession: (id: number, data: string) => invoke<void>("write_session", { id, data }),
  resizeSession: (id: number, cols: number, rows: number) =>
    invoke<void>("resize_session", { id, cols, rows }),
  closeSession: (id: number) => invoke<void>("close_session", { id }),
  sessionTail: (id: number, lines: number) => invoke<string[]>("session_tail", { id, lines }),
};
