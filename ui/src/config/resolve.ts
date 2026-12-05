import type { Folder, ResolvedTerminal, SessionTree, TerminalKey, TerminalSettings } from "./types";

/** Built-in defaults: the bottom layer under every other setting. */
export const DEFAULT_TERMINAL: ResolvedTerminal = {
  // A bare family name; the terminal adds fallback fonts itself.
  font_family: "Cascadia Mono",
  font_size: 14,
  font_weight: "normal",
  font_weight_bold: "bold",
  line_height: 1.1,
  letter_spacing: 0,
  cursor_style: "bar",
  cursor_blink: true,
  scrollback: 10000,
  color_scheme: "system",
  bell: "visual",
  copy_on_select: false,
  right_click: "copy-paste",
  word_separators: " ()[]{}',\"`─‘’│",
  padding: 8,
  bold_is_bright: false,
  minimum_contrast_ratio: 1,
};

export interface Layer {
  /** Shown in the UI, e.g. "Global" or "Folder: Servers". */
  label: string;
  settings: TerminalSettings;
}

export interface Resolved {
  values: ResolvedTerminal;
  /** Which layer each value came from ("Default" for built-ins). */
  sources: Record<TerminalKey, string>;
}

/** Applies layers in order (lowest first) over the defaults. */
export function resolveLayers(layers: Layer[]): Resolved {
  const values = { ...DEFAULT_TERMINAL };
  const sources = Object.fromEntries(Object.keys(DEFAULT_TERMINAL).map((k) => [k, "Default"])) as Record<
    TerminalKey,
    string
  >;
  for (const layer of layers) {
    for (const [k, v] of Object.entries(layer.settings) as [TerminalKey, unknown][]) {
      if (v === undefined || v === null) continue;
      (values as Record<string, unknown>)[k] = v;
      sources[k] = layer.label;
    }
  }
  return { values, sources };
}

/** Folder chain from the top-level folder down to `folderId`. */
export function folderChain(tree: SessionTree, folderId: string | undefined): Folder[] {
  const chain: Folder[] = [];
  const seen = new Set<string>();
  let id = folderId;
  while (id && !seen.has(id)) {
    seen.add(id);
    const f = tree.folders.find((x) => x.id === id);
    if (!f) break;
    chain.unshift(f);
    id = f.parent;
  }
  return chain;
}

export function globalLayer(global: TerminalSettings): Layer {
  return { label: "Global", settings: global };
}

/** Layers that apply to something inside `folderId` (excluding its own). */
export function layersAbove(
  global: TerminalSettings,
  tree: SessionTree,
  folderId: string | undefined,
): Layer[] {
  return [
    globalLayer(global),
    ...folderChain(tree, folderId).map((f) => ({ label: `Folder: ${f.name}`, settings: f.terminal })),
  ];
}

/** Settings for a saved session, or global settings when `sessionId` is unset. */
export function resolveForSession(
  global: TerminalSettings,
  tree: SessionTree,
  sessionId: string | undefined,
): Resolved {
  const session = sessionId ? tree.sessions.find((s) => s.id === sessionId) : undefined;
  if (!session) return resolveLayers([globalLayer(global)]);
  return resolveLayers([
    ...layersAbove(global, tree, session.folder),
    { label: "This session", settings: session.terminal },
  ]);
}

/** Returns a copy of `settings` with `key` set, or removed when `value` is undefined. */
export function withSetting<K extends TerminalKey>(
  settings: TerminalSettings,
  key: K,
  value: TerminalSettings[K] | undefined,
): TerminalSettings {
  const next = { ...settings };
  if (value === undefined) delete next[key];
  else next[key] = value;
  return next;
}
