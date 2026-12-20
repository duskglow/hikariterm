import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import type { ReactNode } from "react";
import { api } from "../api";
import type { Config, DetectedShell, Profile, SessionTree } from "./types";

export const DEFAULT_CONFIG: Config = {
  general: {
    theme: "system",
    default_profile: "",
    open_on_startup: true,
    show_sidebar: true,
    sidebar_width: 260,
    check_updates: true,
  },
  terminal: {},
  profiles: [],
  hidden_profiles: [],
  color_schemes: [],
  keys: [],
  ai: {
    providers: [],
    default_provider: "",
    redact: true,
    redact_local: false,
    context_lines: 40,
    include_hostname: false,
    presets: [],
  },
  mcp: {
    enabled: true,
    allow_write: false,
    redact: true,
    read_minutes: 15,
    write_minutes: 10,
    http_enabled: false,
    http_port: 47821,
  },
};

interface SettingsState {
  ready: boolean;
  config: Config;
  tree: SessionTree;
  detectedShells: DetectedShell[];
  warnings: string[];
  configDir: string | null;
  /** Error from the most recent save, if it failed. */
  saveError: string | null;
}

export interface SettingsContextValue extends SettingsState {
  /** Resolved app theme: true when dark. */
  dark: boolean;
  /** All profiles, including hidden ones (for the settings page). */
  profiles: Profile[];
  /** Profiles offered in menus. */
  visibleProfiles: Profile[];
  defaultProfile: Profile | undefined;
  updateConfig: (fn: (c: Config) => Config) => void;
  updateTree: (fn: (t: SessionTree) => SessionTree) => void;
  dismissWarnings: () => void;
}

const SettingsContext = createContext<SettingsContextValue | null>(null);

export function useSettings(): SettingsContextValue {
  const ctx = useContext(SettingsContext);
  if (!ctx) throw new Error("useSettings must be used inside <SettingsProvider>");
  return ctx;
}

const SAVE_DELAY_MS = 300;

/** Calls `save` with the latest value once changes stop for a moment. */
function useDebouncedSave<T>(save: (v: T) => Promise<void>, onError: (e: string | null) => void) {
  const timer = useRef<number | undefined>(undefined);
  const latest = useRef<T | null>(null);
  const flush = useCallback(() => {
    window.clearTimeout(timer.current);
    timer.current = undefined;
    const v = latest.current;
    latest.current = null;
    if (v !== null) {
      save(v).then(
        () => onError(null),
        (e) => onError(String(e)),
      );
    }
  }, [save, onError]);
  const schedule = useCallback(
    (v: T) => {
      latest.current = v;
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(flush, SAVE_DELAY_MS);
    },
    [flush],
  );
  // Write pending changes if the window closes inside the delay.
  useEffect(() => {
    window.addEventListener("beforeunload", flush);
    return () => window.removeEventListener("beforeunload", flush);
  }, [flush]);
  return schedule;
}

const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
function useSystemDark() {
  return useSyncExternalStore(
    (cb) => {
      darkQuery.addEventListener("change", cb);
      return () => darkQuery.removeEventListener("change", cb);
    },
    () => darkQuery.matches,
  );
}

export function SettingsProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<SettingsState>({
    ready: false,
    config: DEFAULT_CONFIG,
    tree: { folders: [], sessions: [] },
    detectedShells: [],
    warnings: [],
    configDir: null,
    saveError: null,
  });

  useEffect(() => {
    api
      .getSettings()
      .then((snap) =>
        setState((s) => ({
          ...s,
          ready: true,
          // Fill sections missing from older or hand-written files.
          config: {
            ...DEFAULT_CONFIG,
            ...snap.config,
            general: { ...DEFAULT_CONFIG.general, ...snap.config.general },
            ai: { ...DEFAULT_CONFIG.ai, ...snap.config.ai },
            mcp: { ...DEFAULT_CONFIG.mcp, ...snap.config.mcp },
          },
          tree: snap.tree,
          detectedShells: snap.detectedShells,
          warnings: snap.warnings,
          configDir: snap.configDir,
        })),
      )
      .catch((e) => setState((s) => ({ ...s, ready: true, warnings: [`Could not load settings: ${e}`] })));
  }, []);

  const [configError, setConfigError] = useState<string | null>(null);
  const [treeError, setTreeError] = useState<string | null>(null);
  const scheduleConfig = useDebouncedSave(api.saveConfig, setConfigError);
  const scheduleTree = useDebouncedSave(api.saveSessionTree, setTreeError);
  const stateRef = useRef(state);
  stateRef.current = state;

  const updateConfig = useCallback(
    (fn: (c: Config) => Config) => {
      const next = fn(stateRef.current.config);
      stateRef.current = { ...stateRef.current, config: next };
      setState((s) => ({ ...s, config: next }));
      scheduleConfig(next);
    },
    [scheduleConfig],
  );

  const updateTree = useCallback(
    (fn: (t: SessionTree) => SessionTree) => {
      const next = fn(stateRef.current.tree);
      stateRef.current = { ...stateRef.current, tree: next };
      setState((s) => ({ ...s, tree: next }));
      scheduleTree(next);
    },
    [scheduleTree],
  );

  const dismissWarnings = useCallback(() => setState((s) => ({ ...s, warnings: [] })), []);

  const systemDark = useSystemDark();
  const theme = state.config.general.theme;
  const dark = theme === "dark" || (theme === "system" && systemDark);

  const profiles = useMemo<Profile[]>(() => {
    const hidden = new Set(state.config.hidden_profiles);
    const custom: Profile[] = state.config.profiles.map((p) => ({
      id: p.id,
      name: p.name || "(unnamed)",
      command: p.command,
      args: p.args,
      source: "custom",
      hidden: false,
    }));
    const detected: Profile[] = state.detectedShells.map((p) => ({
      id: p.id,
      name: p.name,
      command: p.command,
      args: p.args,
      icon: p.icon,
      source: "detected",
      hidden: hidden.has(p.id),
    }));
    return [...detected, ...custom];
  }, [state.config.profiles, state.config.hidden_profiles, state.detectedShells]);

  const visibleProfiles = useMemo(() => profiles.filter((p) => !p.hidden), [profiles]);
  const defaultProfile =
    visibleProfiles.find((p) => p.id === state.config.general.default_profile) ?? visibleProfiles[0];

  const value: SettingsContextValue = {
    ...state,
    saveError: configError ?? treeError,
    dark,
    profiles,
    visibleProfiles,
    defaultProfile,
    updateConfig,
    updateTree,
    dismissWarnings,
  };
  return <SettingsContext.Provider value={value}>{children}</SettingsContext.Provider>;
}

/** Monospace fonts installed on the system, loaded on first use. */
let fontCache: Promise<string[]> | null = null;
export function useMonospaceFonts(): string[] {
  const [fonts, setFonts] = useState<string[]>([]);
  useEffect(() => {
    fontCache ??= api.listMonospaceFonts().catch(() => []);
    let live = true;
    void fontCache.then((f) => live && setFonts(f));
    return () => {
      live = false;
    };
  }, []);
  return fonts;
}
