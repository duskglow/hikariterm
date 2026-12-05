// Typed wrappers around the Tauri commands in src-tauri/src/commands.rs.
import { Channel, invoke } from "@tauri-apps/api/core";

export interface ShellProfile {
  id: string;
  name: string;
  command: string;
  args: string[];
  cwd?: string | null;
  env: [string, string][];
  icon?: string | null;
}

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

export const api = {
  listShells: () => invoke<ShellProfile[]>("list_shells"),

  openLocalSession: (profileId: string, cols: number, rows: number, onEvent: (e: SessionEvent) => void) => {
    const channel = new Channel<SessionEvent>();
    channel.onmessage = onEvent;
    return invoke<SessionInfo>("open_local_session", { profileId, cols, rows, onEvent: channel });
  },

  writeSession: (id: number, data: string) => invoke<void>("write_session", { id, data }),
  resizeSession: (id: number, cols: number, rows: number) =>
    invoke<void>("resize_session", { id, cols, rows }),
  closeSession: (id: number) => invoke<void>("close_session", { id }),
  sessionTail: (id: number, lines: number) => invoke<string[]>("session_tail", { id, lines }),
};
