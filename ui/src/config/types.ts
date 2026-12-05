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
}

export interface Folder {
  id: string;
  name: string;
  parent?: string;
  terminal: TerminalSettings;
}

export type Connection = { type: "local"; profile: string; cwd?: string };

export interface SavedSession {
  id: string;
  name: string;
  folder?: string;
  connection: Connection;
  terminal: TerminalSettings;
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
