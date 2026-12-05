import type { SavedSession, SessionTree, SshConnection } from "./types";

/** Connection target as the backend's `TargetSpec` expects it. */
export interface TargetSpec {
  label: string;
  host: string;
  port: number;
  user: string;
  keyId?: string;
  useAgent: boolean;
  /** Saved session id, used to find a saved password. */
  secretId?: string;
  keepaliveSecs: number;
  jump?: TargetSpec;
}

export function isSsh(s: SavedSession): s is SavedSession & { connection: SshConnection } {
  return s.connection.type === "ssh";
}

/**
 * Builds the target for a saved SSH session, following jump hosts. A jump
 * chain that loops back on itself is cut at the repeat.
 */
export function targetFor(
  session: SavedSession & { connection: SshConnection },
  tree: SessionTree,
): TargetSpec {
  const seen = new Set<string>();
  const build = (s: SavedSession & { connection: SshConnection }): TargetSpec => {
    seen.add(s.id);
    const c = s.connection;
    const jump = c.jump && !seen.has(c.jump) ? tree.sessions.find((x) => x.id === c.jump) : undefined;
    return {
      label: s.name,
      host: c.host,
      port: c.port || 22,
      user: c.user,
      keyId: c.key,
      useAgent: c.agent,
      secretId: s.id,
      keepaliveSecs: c.keepalive,
      jump: jump && isSsh(jump) ? build(jump) : undefined,
    };
  };
  return build(session);
}

/** Parses quick-connect text: `user@host`, `user@host:port`, `user@[v6addr]:port`. */
export function parseQuickConnect(text: string): { user: string; host: string; port: number } | null {
  const m = /^\s*([^@\s]+)@(\[[^\]]+\]|[^:\s]+)(?::(\d{1,5}))?\s*$/.exec(text);
  if (!m) return null;
  const port = m[3] ? Number(m[3]) : 22;
  if (port < 1 || port > 65535) return null;
  return { user: m[1], host: m[2].replace(/^\[|\]$/g, ""), port };
}
