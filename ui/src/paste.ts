// Shared terminal paste sanitization, shell-safe path quoting, OSC 7 parsing,
// URL validation, and local-address classification.

const BIDI_AND_INVISIBLE = /[\u200B-\u200F\u202A-\u202E\u2066-\u2069\uFEFF]/g;
// Strip bracketed-paste markers (7-bit ESC[200~ / ESC[201~ and 8-bit CSI 0x9b).
const BRACKETED_PASTE_MARKERS = /(?:\x1b\[|\x9b)20[01]~/g;
// Strip all C0 controls except \t (0x09) and \n (0x0a), plus DEL (0x7f) and C1 (0x80-0x9f).
const DANGEROUS_CONTROLS = /[\x00-\x08\x0b-\x1f\x7f-\x9f]/g;

/**
 * Sanitizes untrusted text (clipboard or AI "Insert") before passing to xterm.paste():
 * - Normalizes CRLF/CR to LF
 * - Removes bracketed-paste breakout markers (\x1b[201~, \x9b201~)
 * - Removes C0/C1 control characters (including ESC, Ctrl-C, Ctrl-D, BS, Ctrl-U)
 *   and Unicode BiDi/invisible formatting characters.
 */
export function sanitizePaste(text: string): string {
  return text
    .replace(/\r\n?/g, "\n")
    .replace(BRACKETED_PASTE_MARKERS, "")
    .replace(DANGEROUS_CONTROLS, "")
    .replace(BIDI_AND_INVISIBLE, "");
}

export type ShellFamily = "powershell" | "cmd" | "posix";

/** Quotes a local file path safely for the target shell family. */
export function quotePathForShell(path: string, family: ShellFamily): string {
  const clean = sanitizePaste(path).replace(/\n+/g, "");
  if (!clean) return "";
  if (family === "powershell") {
    // PowerShell single-quoted strings are completely literal; only '' escapes '.
    return /[\s"'&|;()<>^%$`{}[\]#,@~!]/.test(clean) ? `'${clean.replace(/'/g, "''")}'` : clean;
  }
  if (family === "cmd") {
    // In cmd.exe, %VAR% expands even inside double quotes; escape % as %% and
    // strip embedded double quotes which cmd cannot backslash-escape reliably.
    const safe = clean.replace(/"/g, "").replace(/%/g, "%%");
    return /[\s&|;()<>^%!]/.test(safe) ? `"${safe}"` : safe;
  }
  // POSIX shells (bash, zsh, sh, Git Bash, WSL): single quotes disable all expansion.
  return /[\s"'&|;()<>^%$`\\!*?[\]{}~#]/.test(clean) ? `'${clean.replace(/'/g, `'\\''`)}'` : clean;
}

/**
 * Parses an OSC 7 `file://host/path` payload into a sanitized POSIX path,
 * rejecting control characters, BiDi overrides, NUL bytes, and `..` traversal.
 */
export function parseOsc7Cwd(data: string): string | null {
  // Reject raw `..` traversal segments before URL normalization resolves them.
  const rawMatch = /^file:\/\/[^/]*(\/.*)$/i.exec(data);
  if (!rawMatch) return null;
  if (rawMatch[1].split("/").some((s) => s === "..")) return null;
  let url: URL;
  try {
    url = new URL(data);
  } catch {
    return null;
  }
  if (url.protocol !== "file:") return null;
  let path: string;
  try {
    path = decodeURIComponent(url.pathname);
  } catch {
    return null;
  }
  if (!path.startsWith("/")) return null;
  if (/[\x00-\x1f\x7f-\x9f]/.test(path) || BIDI_AND_INVISIBLE.test(path)) return null;
  const segments = path.split("/");
  if (segments.some((s) => s === "..")) return null;
  return path;
}

/** Validates an external URL strictly to http:// or https:// with no control chars. */
export function validateExternalUrl(raw: string): string | null {
  if (/[\x00-\x1f\x7f-\x9f]/.test(raw) || BIDI_AND_INVISIBLE.test(raw)) return null;
  try {
    const u = new URL(raw);
    if (u.protocol !== "http:" && u.protocol !== "https:") return null;
    return u.toString();
  } catch {
    return null;
  }
}

const IPV4_LOOPBACK =
  /^127\.(?:25[0-5]|2[0-4]\d|1?\d?\d)\.(?:25[0-5]|2[0-4]\d|1?\d?\d)\.(?:25[0-5]|2[0-4]\d|1?\d?\d)$/;

/** Mirrors `hikari_llm::is_local` strictly without prefix bypasses like `127.evil.com`. */
export function isLocalAddress(baseUrl: string, kind: string): boolean {
  if (!baseUrl.trim()) return kind === "ollama";
  try {
    const host = new URL(baseUrl).hostname.replace(/^\[|\]$/g, "").toLowerCase();
    return host === "localhost" || host.endsWith(".localhost") || host === "::1" || IPV4_LOOPBACK.test(host);
  } catch {
    return false;
  }
}

/** Renders control characters visibly for security approval dialogs. */
export function formatVisibleControls(text: string): string {
  return text.replace(/[\x00-\x08\x0b-\x1f\x7f]/g, (ch) => {
    const code = ch.charCodeAt(0);
    if (code === 0x1b) return "␛";
    if (code === 0x7f) return "␡";
    return `^${String.fromCharCode(code + 64)}`;
  });
}
