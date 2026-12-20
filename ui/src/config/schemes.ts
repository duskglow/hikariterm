import type { ITheme } from "@xterm/xterm";
import type { ColorScheme } from "./types";

/** Scheme name that follows the app's light/dark theme. */
export const SYSTEM_SCHEME = "system";

type Palette = Omit<ColorScheme, "name">;

function scheme(name: string, p: Palette): ColorScheme {
  return { name, ...p };
}

// Built-in schemes. Values follow each scheme's published palette.
export const BUILTIN_SCHEMES: ColorScheme[] = [
  scheme("Hikari Dark", {
    background: "#16181d",
    foreground: "#d8dee9",
    cursor: "#f5c26b",
    selection_background: "#3b4252",
    black: "#21252b",
    red: "#e06c75",
    green: "#98c379",
    yellow: "#e5c07b",
    blue: "#61afef",
    magenta: "#c678dd",
    cyan: "#56b6c2",
    white: "#d8dee9",
    bright_black: "#5c6370",
    bright_red: "#ef8a92",
    bright_green: "#b5e090",
    bright_yellow: "#f5d08b",
    bright_blue: "#82c4ff",
    bright_magenta: "#dc9cf0",
    bright_cyan: "#7dd3dd",
    bright_white: "#ffffff",
  }),
  scheme("Hikari Light", {
    background: "#fbfbfb",
    foreground: "#2e3440",
    cursor: "#c2410c",
    selection_background: "#bcd3f5",
    black: "#2e3440",
    red: "#c0392b",
    green: "#2e7d32",
    yellow: "#9a6700",
    blue: "#0b5cad",
    magenta: "#8e44ad",
    cyan: "#00838f",
    white: "#d0d4da",
    bright_black: "#6b7280",
    bright_red: "#e05545",
    bright_green: "#43a047",
    bright_yellow: "#b7860b",
    bright_blue: "#1e73d0",
    bright_magenta: "#a95bc6",
    bright_cyan: "#0097a7",
    bright_white: "#ffffff",
  }),
  scheme("Campbell", {
    background: "#0c0c0c",
    foreground: "#cccccc",
    cursor: "#ffffff",
    selection_background: "#ffffff",
    black: "#0c0c0c",
    red: "#c50f1f",
    green: "#13a10e",
    yellow: "#c19c00",
    blue: "#0037da",
    magenta: "#881798",
    cyan: "#3a96dd",
    white: "#cccccc",
    bright_black: "#767676",
    bright_red: "#e74856",
    bright_green: "#16c60c",
    bright_yellow: "#f9f1a5",
    bright_blue: "#3b78ff",
    bright_magenta: "#b4009e",
    bright_cyan: "#61d6d6",
    bright_white: "#f2f2f2",
  }),
  scheme("One Half Dark", {
    background: "#282c34",
    foreground: "#dcdfe4",
    cursor: "#a3b3cc",
    selection_background: "#474e5d",
    black: "#282c34",
    red: "#e06c75",
    green: "#98c379",
    yellow: "#e5c07b",
    blue: "#61afef",
    magenta: "#c678dd",
    cyan: "#56b6c2",
    white: "#dcdfe4",
    bright_black: "#5a6374",
    bright_red: "#e06c75",
    bright_green: "#98c379",
    bright_yellow: "#e5c07b",
    bright_blue: "#61afef",
    bright_magenta: "#c678dd",
    bright_cyan: "#56b6c2",
    bright_white: "#dcdfe4",
  }),
  scheme("One Half Light", {
    background: "#fafafa",
    foreground: "#383a42",
    cursor: "#4f525d",
    selection_background: "#bfceff",
    black: "#383a42",
    red: "#e45649",
    green: "#50a14f",
    yellow: "#c18401",
    blue: "#0184bc",
    magenta: "#a626a4",
    cyan: "#0997b3",
    white: "#fafafa",
    bright_black: "#4f525d",
    bright_red: "#df6c75",
    bright_green: "#98c379",
    bright_yellow: "#e4c07a",
    bright_blue: "#61afef",
    bright_magenta: "#c577dd",
    bright_cyan: "#56b5c1",
    bright_white: "#ffffff",
  }),
  scheme("Solarized Dark", {
    background: "#002b36",
    foreground: "#839496",
    cursor: "#93a1a1",
    selection_background: "#073642",
    black: "#073642",
    red: "#dc322f",
    green: "#859900",
    yellow: "#b58900",
    blue: "#268bd2",
    magenta: "#d33682",
    cyan: "#2aa198",
    white: "#eee8d5",
    bright_black: "#002b36",
    bright_red: "#cb4b16",
    bright_green: "#586e75",
    bright_yellow: "#657b83",
    bright_blue: "#839496",
    bright_magenta: "#6c71c4",
    bright_cyan: "#93a1a1",
    bright_white: "#fdf6e3",
  }),
  scheme("Solarized Light", {
    background: "#fdf6e3",
    foreground: "#657b83",
    cursor: "#586e75",
    selection_background: "#eee8d5",
    black: "#073642",
    red: "#dc322f",
    green: "#859900",
    yellow: "#b58900",
    blue: "#268bd2",
    magenta: "#d33682",
    cyan: "#2aa198",
    white: "#eee8d5",
    bright_black: "#002b36",
    bright_red: "#cb4b16",
    bright_green: "#586e75",
    bright_yellow: "#657b83",
    bright_blue: "#839496",
    bright_magenta: "#6c71c4",
    bright_cyan: "#93a1a1",
    bright_white: "#fdf6e3",
  }),
  scheme("Dracula", {
    background: "#282a36",
    foreground: "#f8f8f2",
    cursor: "#f8f8f2",
    selection_background: "#44475a",
    black: "#21222c",
    red: "#ff5555",
    green: "#50fa7b",
    yellow: "#f1fa8c",
    blue: "#bd93f9",
    magenta: "#ff79c6",
    cyan: "#8be9fd",
    white: "#f8f8f2",
    bright_black: "#6272a4",
    bright_red: "#ff6e6e",
    bright_green: "#69ff94",
    bright_yellow: "#ffffa5",
    bright_blue: "#d6acff",
    bright_magenta: "#ff92df",
    bright_cyan: "#a4ffff",
    bright_white: "#ffffff",
  }),
  scheme("Tango Dark", {
    background: "#000000",
    foreground: "#d3d7cf",
    cursor: "#ffffff",
    selection_background: "#3465a4",
    black: "#000000",
    red: "#cc0000",
    green: "#4e9a06",
    yellow: "#c4a000",
    blue: "#3465a4",
    magenta: "#75507b",
    cyan: "#06989a",
    white: "#d3d7cf",
    bright_black: "#555753",
    bright_red: "#ef2929",
    bright_green: "#8ae234",
    bright_yellow: "#fce94f",
    bright_blue: "#729fcf",
    bright_magenta: "#ad7fa8",
    bright_cyan: "#34e2e2",
    bright_white: "#eeeeec",
  }),
];

export function allSchemes(custom: ColorScheme[]): ColorScheme[] {
  const names = new Set(custom.map((s) => s.name));
  return [...custom, ...BUILTIN_SCHEMES.filter((s) => !names.has(s.name))];
}

/** Picks the scheme for a setting value, resolving "system" by app theme. */
export function findScheme(name: string, custom: ColorScheme[], dark: boolean): ColorScheme {
  const wanted = name === SYSTEM_SCHEME ? (dark ? "Hikari Dark" : "Hikari Light") : name;
  return allSchemes(custom).find((s) => s.name === wanted) ?? BUILTIN_SCHEMES[dark ? 0 : 1];
}

export function toXtermTheme(s: ColorScheme): ITheme {
  return {
    background: s.background,
    foreground: s.foreground,
    cursor: s.cursor,
    cursorAccent: s.background,
    selectionBackground: withAlpha(s.selection_background, 0xaa),
    black: s.black,
    red: s.red,
    green: s.green,
    yellow: s.yellow,
    blue: s.blue,
    magenta: s.magenta,
    cyan: s.cyan,
    white: s.white,
    brightBlack: s.bright_black,
    brightRed: s.bright_red,
    brightGreen: s.bright_green,
    brightYellow: s.bright_yellow,
    brightBlue: s.bright_blue,
    brightMagenta: s.bright_magenta,
    brightCyan: s.bright_cyan,
    brightWhite: s.bright_white,
  };
}

function withAlpha(hex: string, alpha: number): string {
  return /^#[0-9a-f]{6}$/i.test(hex) ? hex + alpha.toString(16).padStart(2, "0") : hex;
}

/** Relative luminance check, used to pick a readable UI around a scheme. */
export function isDarkColor(hex: string): boolean {
  const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})/i.exec(hex);
  if (!m) return true;
  const [r, g, b] = m.slice(1).map((h) => parseInt(h, 16) / 255);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.5;
}

// ---------------------------------------------------------------- importers

const WT_KEYS: Record<string, keyof Palette> = {
  background: "background",
  foreground: "foreground",
  cursorColor: "cursor",
  selectionBackground: "selection_background",
  black: "black",
  red: "red",
  green: "green",
  yellow: "yellow",
  blue: "blue",
  purple: "magenta",
  cyan: "cyan",
  white: "white",
  brightBlack: "bright_black",
  brightRed: "bright_red",
  brightGreen: "bright_green",
  brightYellow: "bright_yellow",
  brightBlue: "bright_blue",
  brightPurple: "bright_magenta",
  brightCyan: "bright_cyan",
  brightWhite: "bright_white",
};

const ITERM_KEYS: Record<string, keyof Palette> = {
  "Background Color": "background",
  "Foreground Color": "foreground",
  "Cursor Color": "cursor",
  "Selection Color": "selection_background",
  "Ansi 0 Color": "black",
  "Ansi 1 Color": "red",
  "Ansi 2 Color": "green",
  "Ansi 3 Color": "yellow",
  "Ansi 4 Color": "blue",
  "Ansi 5 Color": "magenta",
  "Ansi 6 Color": "cyan",
  "Ansi 7 Color": "white",
  "Ansi 8 Color": "bright_black",
  "Ansi 9 Color": "bright_red",
  "Ansi 10 Color": "bright_green",
  "Ansi 11 Color": "bright_yellow",
  "Ansi 12 Color": "bright_blue",
  "Ansi 13 Color": "bright_magenta",
  "Ansi 14 Color": "bright_cyan",
  "Ansi 15 Color": "bright_white",
};

/**
 * Parses a Windows Terminal scheme (one object or an array, as found under
 * "schemes" in settings.json) or an iTerm2 `.itermcolors` file.
 * Throws with a readable message on bad input.
 */
const HEX_COLOR = /^#(?:[0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i;

export function importSchemes(text: string, fallbackName: string): ColorScheme[] {
  const trimmed = text.trim();
  if (trimmed.startsWith("<")) return [importITerm(trimmed, fallbackName)];

  let data: unknown;
  try {
    data = JSON.parse(trimmed);
  } catch {
    throw new Error("Not valid JSON or .itermcolors XML.");
  }
  if (!data || typeof data !== "object") {
    throw new Error("Scheme must be a JSON object or array.");
  }
  const obj = data as { schemes?: unknown };
  const list = Array.isArray(data) ? data : Array.isArray(obj.schemes) ? obj.schemes : [data];
  return list.map((item, i) =>
    importWindowsTerminal(item, `${fallbackName}${list.length > 1 ? ` ${i + 1}` : ""}`),
  );
}

function importWindowsTerminal(item: unknown, fallbackName: string): ColorScheme {
  if (!item || typeof item !== "object" || Array.isArray(item)) {
    throw new Error("Scheme must be a JSON object.");
  }
  const src = item as Record<string, unknown>;
  const out = blankScheme(typeof src.name === "string" && src.name.trim() ? src.name.trim() : fallbackName);
  for (const [wt, key] of Object.entries(WT_KEYS)) {
    const v = src[wt];
    if (typeof v === "string") {
      const normalized = v.trim().toLowerCase();
      if (!HEX_COLOR.test(normalized)) {
        throw new Error(`"${out.name}" has invalid color value for ${wt}: "${v}".`);
      }
      out[key] = normalized;
    }
  }
  return finish(out);
}

function importITerm(xml: string, name: string): ColorScheme {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  if (doc.querySelector("parsererror")) throw new Error("Could not parse the .itermcolors file.");
  const root = doc.querySelector("plist > dict");
  if (!root) throw new Error("Not an .itermcolors file.");
  const out = blankScheme(name);
  const kids = Array.from(root.children);
  for (let i = 0; i < kids.length - 1; i++) {
    if (kids[i].tagName !== "key") continue;
    const rawKey = kids[i].textContent ?? "";
    if (!Object.hasOwn(ITERM_KEYS, rawKey)) continue;
    const key = ITERM_KEYS[rawKey];
    const dict = kids[i + 1];
    if (dict.tagName !== "dict") continue;
    const comp: Record<string, number> = Object.create(null);
    const parts = Array.from(dict.children);
    for (let j = 0; j < parts.length - 1; j++) {
      if (parts[j].tagName === "key") {
        const parsed = parseFloat(parts[j + 1].textContent ?? "0");
        comp[parts[j].textContent ?? ""] = Number.isFinite(parsed) ? parsed : 0;
      }
    }
    const hex = (c: number | undefined) => {
      const n = c !== undefined && Number.isFinite(c) ? c : 0;
      return Math.round(Math.min(1, Math.max(0, n)) * 255)
        .toString(16)
        .padStart(2, "0");
    };
    out[key] = `#${hex(comp["Red Component"])}${hex(comp["Green Component"])}${hex(comp["Blue Component"])}`;
  }
  return finish(out);
}

function blankScheme(name: string): ColorScheme {
  const s = { name } as ColorScheme;
  for (const key of Object.values(WT_KEYS)) s[key] = "";
  return s;
}

/** Fills gaps (cursor, selection, bright colors) from related colors. */
function finish(s: ColorScheme): ColorScheme {
  if (!s.background || !s.foreground) throw new Error(`"${s.name}" is missing background or foreground.`);
  const base = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"] as const;
  for (const c of base) {
    if (!s[c]) throw new Error(`"${s.name}" is missing the ${c} color.`);
    const bright = `bright_${c}` as const;
    if (!s[bright]) s[bright] = s[c];
  }
  if (!s.cursor) s.cursor = s.foreground;
  if (!s.selection_background) s.selection_background = s.bright_black;
  return s;
}
