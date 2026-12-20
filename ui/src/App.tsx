import { useCallback, useEffect, useRef, useState } from "react";
import {
  Button,
  Caption1,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  FluentProvider,
  makeStyles,
  Menu,
  MenuButton,
  MenuDivider,
  MenuGroup,
  MenuGroupHeader,
  MenuItem,
  MenuItemRadio,
  MenuList,
  MenuPopover,
  MenuTrigger,
  MessageBar,
  MessageBarActions,
  MessageBarBody,
  Subtitle2,
  Tab,
  TabList,
  tokens,
  Tooltip,
  webDarkTheme,
  webLightTheme,
} from "@fluentui/react-components";
import {
  AddRegular,
  ArrowSwapRegular,
  FolderRegular,
  MoreHorizontalRegular,
  SparkleRegular,
  DismissRegular,
  PanelLeftRegular,
  SettingsRegular,
  SplitHorizontalRegular,
  SplitVerticalRegular,
  WindowConsoleRegular,
} from "@fluentui/react-icons";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api } from "./api";
import { SettingsProvider, useSettings } from "./config/store";
import { quotePathForShell, type ShellFamily } from "./paste";
import { isFinished, TransfersProvider, useTransfers } from "./transfers";
import { FilesPanel } from "./components/FilesPanel";
import { TransfersPanel } from "./components/TransfersPanel";
import type { LocalConnection, Profile, SavedSession, SessionTree } from "./config/types";
import { isSsh, targetFor } from "./config/ssh";
import type { Launch } from "./TerminalView";
import { leafIds, type SplitDir } from "./panes";
import { matchShortcut } from "./shortcuts";
import { useTabOverflow } from "./tabOverflow";
import { autoDirFor, useWorkspace, type PaneState, type TabState } from "./workspace";
import { AskAboutSelection, PaneArea } from "./components/PaneArea";
import { AssistantPanel } from "./components/AssistantPanel";
import { AssistantProvider, tidyOutput, useAssistant } from "./ai/assistant";
import { terminals } from "./terminals";
import { PromptHost } from "./components/PromptHost";
import { McpHost, McpProvider, McpStatusButton } from "./mcp";
import { UpdateButton, useStartupUpdateCheck, useUpdates } from "./updates";
import { SettingsPage, type Section as SettingsSection } from "./components/SettingsPage";
import { Sidebar, type OpenWhere } from "./components/Sidebar";

const useStyles = makeStyles({
  root: {
    height: "100%",
    display: "flex",
    flexDirection: "column",
    backgroundColor: tokens.colorNeutralBackground2,
  },
  header: {
    display: "flex",
    alignItems: "center",
    gap: "4px",
    paddingInline: "6px",
    minHeight: "40px",
    borderBottom: `1px solid ${tokens.colorNeutralStroke2}`,
    backgroundColor: tokens.colorNeutralBackground3,
  },
  tabs: { overflowX: "auto", flexShrink: 1, minWidth: 0, scrollbarWidth: "none" },
  spacer: { flexGrow: 1 },
  tabLabel: { display: "inline-flex", alignItems: "center", gap: "6px" },
  exited: { opacity: 0.55, fontStyle: "italic" },
  paneCount: { color: tokens.colorNeutralForeground3 },
  activity: {
    width: "7px",
    height: "7px",
    borderRadius: "50%",
    flexShrink: 0,
    backgroundColor: tokens.colorBrandForeground1,
  },
  allTabs: { position: "relative", display: "inline-flex" },
  // New output in a tab that's scrolled out of sight.
  allTabsActivity: { position: "absolute", top: "3px", right: "3px", pointerEvents: "none" },
  menuTabLabel: { display: "inline-flex", alignItems: "center", gap: "6px" },
  allTabsPopover: { maxHeight: "70vh", overflowY: "auto" },
  close: {
    display: "inline-flex",
    borderRadius: tokens.borderRadiusSmall,
    padding: "2px",
    color: tokens.colorNeutralForeground3,
    ":hover": {
      backgroundColor: tokens.colorSubtleBackgroundHover,
      color: tokens.colorNeutralForeground1,
    },
  },
  middle: { display: "flex", flexGrow: 1, minHeight: 0 },
  main: { position: "relative", flexGrow: 1, minWidth: 0, display: "flex", flexDirection: "column" },
  warnings: { padding: "8px", display: "flex", flexDirection: "column", gap: "6px" },
  body: { position: "relative", flexGrow: 1, minHeight: 0 },
  empty: {
    position: "absolute",
    inset: 0,
    display: "flex",
    flexDirection: "column",
    alignItems: "center",
    justifyContent: "center",
    gap: "12px",
  },
  emptyButtons: {
    display: "flex",
    flexWrap: "wrap",
    gap: "8px",
    justifyContent: "center",
    maxWidth: "640px",
  },
  status: {
    display: "flex",
    justifyContent: "space-between",
    gap: "12px",
    paddingInline: "10px",
    minHeight: "24px",
    alignItems: "center",
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
    backgroundColor: tokens.colorNeutralBackground3,
    color: tokens.colorNeutralForeground3,
  },
  statusRight: { display: "flex", alignItems: "center", gap: "12px" },
});

export function App() {
  return (
    <SettingsProvider>
      <Shell />
    </SettingsProvider>
  );
}

const launchFromProfile = (p: Profile): Launch => ({ kind: "local", profileId: p.id, title: p.name });
const launchFromSaved = (s: SavedSession, tree: SessionTree): Launch => {
  if (isSsh(s)) {
    return {
      kind: "ssh",
      target: targetFor(s, tree),
      term: s.connection.term,
      title: s.name,
      savedSessionId: s.id,
    };
  }
  const c = s.connection as LocalConnection;
  return { kind: "local", profileId: c.profile, cwd: c.cwd, title: s.name, savedSessionId: s.id };
};

/** Status bar text for a pane: what it is and whether it is running. */
function paneStatus(p: PaneState): string {
  const kind = p.launch.kind === "ssh" ? "ssh" : "local";
  let state: string;
  if (p.exited && !p.session) state = p.launch.kind === "ssh" ? "not connected" : "not started";
  else if (p.exited) state = `exited${p.exitCode != null ? ` (${p.exitCode})` : ""}`;
  else if (!p.session) state = p.launch.kind === "ssh" ? "connecting" : "starting";
  else state = "";
  return [p.launch.title, kind, state].filter(Boolean).join(" · ");
}

/** An unsaved SSH connection from the quick-connect box. */
const launchQuick = (user: string, host: string, port: number): Launch => {
  const label = `${user}@${host}${port !== 22 ? `:${port}` : ""}`;
  return {
    kind: "ssh",
    title: label,
    target: { label, host, port, user, useAgent: true, keepaliveSecs: 30 },
  };
};

function Shell() {
  const { dark } = useSettings();
  return (
    // Layout lives on an inner div: Fluent copies the provider's className onto
    // its portal container (tooltips, menus), which would then cover the window.
    <FluentProvider theme={dark ? webDarkTheme : webLightTheme} style={{ height: "100%" }}>
      <TransfersProvider>
        <AssistantProvider>
          <McpProvider>
            <Main />
          </McpProvider>
        </AssistantProvider>
      </TransfersProvider>
      <PromptHost />
      <McpHost />
    </FluentProvider>
  );
}

const FILES_WIDTH_KEY = "hikariterm.files.width";
const loadFilesWidth = () => {
  try {
    return Number(localStorage.getItem(FILES_WIDTH_KEY)) || 340;
  } catch {
    return 340;
  }
};

/** Determines shell quoting family from profile metadata. */
function shellFamilyFor(profile: Profile | undefined): ShellFamily {
  const hint = `${profile?.icon ?? ""} ${profile?.command ?? ""} ${profile?.id ?? ""}`.toLowerCase();
  if (hint.includes("powershell") || hint.includes("pwsh")) return "powershell";
  if (hint.includes("cmd.exe") || profile?.icon === "cmd" || profile?.id === "cmd") return "cmd";
  return "posix";
}

type DropTarget = { kind: "files" } | { kind: "pane"; paneId: string } | null;

interface PendingUpload {
  sessionId: number;
  hostLabel: string;
  paths: string[];
  dir: string;
}

function Main() {
  const styles = useStyles();
  const settings = useSettings();
  const transfers = useTransfers();
  const assistant = useAssistant();
  /** The right-hand dock shows the Files panel or the assistant. */
  const [dock, setDock] = useState<"files" | "ai" | null>(null);
  const filesOpen = dock === "files";
  const [filesWidth, setFilesWidth] = useState(loadFilesWidth);
  const [dropTarget, setDropTarget] = useState<DropTarget>(null);
  const [pendingUpload, setPendingUpload] = useState<PendingUpload | null>(null);
  const [launchError, setLaunchError] = useState<string | null>(null);
  /** Folder shown in the Files panel per backend session id. */
  const filesPath = useRef(new Map<number, string>());
  const {
    ready,
    config,
    profiles,
    visibleProfiles,
    defaultProfile,
    updateConfig,
    warnings,
    dismissWarnings,
  } = settings;
  const ws = useWorkspace();
  const { tabs, panes, activeTab } = ws.state;
  const [showSettings, setShowSettings] = useState(false);
  const [settingsSection, setSettingsSection] = useState<SettingsSection | undefined>();
  const bodyRef = useRef<HTMLDivElement>(null);
  useStartupUpdateCheck(ready && config.general.check_updates);
  const { info: appInfo } = useUpdates();

  // Prune filesPath entries for sessions that are no longer open.
  useEffect(() => {
    const activeIds = new Set<number>();
    for (const p of Object.values(panes)) {
      if (p.session?.id !== undefined) activeIds.add(p.session.id);
    }
    for (const id of filesPath.current.keys()) {
      if (!activeIds.has(id)) filesPath.current.delete(id);
    }
  }, [panes]);

  const active = tabs.find((t) => t.id === activeTab);
  const focusedPane = active ? panes[active.focused] : undefined;
  const sidebar = config.general.show_sidebar;

  // ------------------------------------------------------ AI assistant
  const askState = useRef({ panes, config, tree: settings.tree, os: appInfo?.os });
  askState.current = { panes, config, tree: settings.tree, os: appInfo?.os };
  const { setAttachment } = assistant;

  /** Opens the assistant with the pane's selection (if any) and recent output. */
  const askAbout = useCallback(
    async (paneId: string) => {
      setDock("ai");
      const { panes, config, os } = askState.current;
      const pane = panes[paneId];
      const selection = terminals.get(paneId)?.selection() ?? "";
      if (!pane || !selection.trim()) return;
      const l = pane.launch;
      let context: string | null = null;
      const n = config.ai.context_lines;
      if (n > 0) context = tidyOutput(terminals.get(paneId)?.recentLines(n) ?? []) || null;
      const osLabel =
        os === "windows"
          ? "Windows"
          : os === "linux"
            ? "Linux"
            : os === "macos"
              ? "macOS"
              : navigator.userAgent.includes("Windows")
                ? "Windows"
                : "Linux";
      const source =
        l.kind === "ssh"
          ? config.ai.include_hostname
            ? `SSH session to ${l.target.user}@${l.target.host}`
            : "an SSH session to a remote server"
          : `local ${l.title} on ${osLabel}`;
      const label = l.kind === "ssh" ? `${l.target.user}@${l.target.host}` : l.title;
      setAttachment({ selection, context, source, label, paneId, savedSessionId: l.savedSessionId });
    },
    [setAttachment],
  );

  const sessionProvider = focusedPane?.launch.savedSessionId
    ? settings.tree.sessions.find((s) => s.id === focusedPane.launch.savedSessionId)?.ai_provider
    : undefined;

  // Open the default shell once settings are loaded.
  const started = useRef(false);
  useEffect(() => {
    if (!ready || started.current) return;
    started.current = true;
    if (config.general.open_on_startup && defaultProfile) ws.openTab(launchFromProfile(defaultProfile));
  }, [ready, config.general.open_on_startup, defaultProfile, ws]);

  const split = useCallback(
    (dir: SplitDir | "auto", launch?: Launch) => {
      const tab = ws.state.tabs.find((t) => t.id === ws.state.activeTab);
      if (!tab) {
        if (launch) ws.openTab(launch);
        return;
      }
      const from = ws.state.panes[tab.focused];
      const targetLaunch = launch ?? from?.launch;
      if (!targetLaunch) return;
      const body = bodyRef.current;
      const d = dir === "auto" ? autoDirFor(tab, body?.clientWidth ?? 1, body?.clientHeight ?? 1) : dir;
      ws.split(tab.id, tab.focused, d, targetLaunch);
    },
    [ws],
  );

  const openSaved = useCallback(
    (s: SavedSession, where: OpenWhere) => {
      setShowSettings(false);
      setLaunchError(null);
      let launch: Launch;
      try {
        launch = launchFromSaved(s, settings.tree);
      } catch (e) {
        setLaunchError(e instanceof Error ? e.message : String(e));
        return;
      }
      if (where === "tab") ws.openTab(launch);
      else split(where === "right" ? "row" : "column", launch);
    },
    [ws, split, settings.tree],
  );

  const toggleSidebar = useCallback(
    () => updateConfig((c) => ({ ...c, general: { ...c.general, show_sidebar: !c.general.show_sidebar } })),
    [updateConfig],
  );

  // App-wide keyboard shortcuts.
  const shortcutStateRef = useRef({ ws, split, defaultProfile, showSettings, toggleSidebar, askAbout });
  shortcutStateRef.current = { ws, split, defaultProfile, showSettings, toggleSidebar, askAbout };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Do not close panes or move focus behind an open modal dialog.
      if (document.querySelector('[role="dialog"], [role="alertdialog"]')) return;
      const action = matchShortcut(e);
      if (!action) return;
      e.preventDefault();
      e.stopPropagation();
      const { ws, split, defaultProfile, showSettings, toggleSidebar, askAbout } = shortcutStateRef.current;
      const tab = ws.state.tabs.find((t) => t.id === ws.state.activeTab);
      switch (action) {
        case "new-tab": {
          const launch = tab ? ws.state.panes[tab.focused]?.launch : undefined;
          if (launch) ws.openTab(launch);
          else if (defaultProfile) ws.openTab(launchFromProfile(defaultProfile));
          setShowSettings(false);
          break;
        }
        case "close-pane":
          if (showSettings) setShowSettings(false);
          else if (tab) ws.closePane(tab.focused);
          break;
        case "next-tab":
          ws.cycleTab(1);
          break;
        case "prev-tab":
          ws.cycleTab(-1);
          break;
        case "split-auto":
          split("auto");
          break;
        case "split-right":
          split("row");
          break;
        case "split-down":
          split("column");
          break;
        case "focus-left":
          ws.moveFocus("left");
          break;
        case "focus-right":
          ws.moveFocus("right");
          break;
        case "focus-up":
          ws.moveFocus("up");
          break;
        case "focus-down":
          ws.moveFocus("down");
          break;
        case "toggle-sidebar":
          toggleSidebar();
          break;
        case "toggle-files":
          setDock((d) => (d === "files" ? null : "files"));
          break;
        case "ask-ai": {
          const paneId = tab?.focused;
          if (paneId && terminals.get(paneId)?.selection().trim()) void askAbout(paneId);
          else setDock((d) => (d === "ai" ? null : "ai"));
          break;
        }
        case "open-settings":
          setShowSettings((v) => !v);
          break;
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  const tabTitle = (t: TabState) => {
    const p = panes[t.focused];
    return p?.launch.title ?? "Terminal";
  };
  const tabHasActivity = (t: TabState) => leafIds(t.root).some((id) => panes[id]?.activity);
  const tabStrip = useTabOverflow(
    activeTab,
    tabs.map((t) => `${t.id}:${tabTitle(t)}:${leafIds(t.root).length}`).join("\n"),
  );

  const savedSessions = settings.tree.sessions;

  // ------------------------------------------------------ drag and drop
  // Files dropped on an SSH pane (or the Files panel) are uploaded; on a
  // local pane their paths are typed into the shell.
  const panesRef = useRef(panes);
  panesRef.current = panes;
  const focusedRef = useRef(focusedPane);
  focusedRef.current = focusedPane;
  const profilesRef = useRef(profiles);
  profilesRef.current = profiles;
  const filesOpenRef = useRef(filesOpen);
  filesOpenRef.current = filesOpen;

  const targetAt = useCallback((x: number, y: number): DropTarget => {
    const el = document.elementFromPoint(x / window.devicePixelRatio, y / window.devicePixelRatio);
    if (el?.closest('[data-drop="files"]')) return { kind: "files" };
    const paneId = el?.closest<HTMLElement>("[data-pane-id]")?.dataset.paneId;
    return paneId ? { kind: "pane", paneId } : null;
  }, []);

  /** Remote folder an upload to this pane goes to. Prefers the Files panel when open. */
  const uploadDir = useCallback(async (p: PaneState): Promise<string | null> => {
    const id = p.session?.id;
    if (id === undefined) return null;
    if (filesOpenRef.current) {
      const explicit = filesPath.current.get(id);
      if (explicit) return explicit;
    }
    return p.cwd ?? filesPath.current.get(id) ?? (await api.sftpHome(id).catch(() => null));
  }, []);

  const { upload } = transfers;
  useEffect(() => {
    let paths: string[] = [];
    const unlisten = getCurrentWebview().onDragDropEvent((event) => {
      const e = event.payload;
      if (e.type === "leave") {
        paths = [];
        setDropTarget(null);
        return;
      }
      if (e.type === "enter") paths = [...e.paths];
      const target = targetAt(e.position.x, e.position.y);
      if (e.type !== "drop") {
        setDropTarget(target);
        return;
      }
      setDropTarget(null);
      const dropped = e.paths.length ? [...e.paths] : [...paths];
      paths = [];
      if (!target || dropped.length === 0) return;
      if (target.kind === "files") {
        const p = focusedRef.current;
        const id = p?.session?.id;
        const dir = id !== undefined ? filesPath.current.get(id) : undefined;
        if (id !== undefined && dir) void upload(id, dropped, dir);
        return;
      }
      const pane = panesRef.current[target.paneId];
      if (!pane?.session || pane.exited) return;
      if (pane.launch.kind === "ssh") {
        const sessionId = pane.session.id;
        const hostLabel = `${pane.launch.target.user}@${pane.launch.target.host}`;
        void uploadDir(pane).then((dir) => {
          // Confirm the destination folder when dropping onto a terminal pane so
          // untrusted OSC 7 terminal output cannot silently redirect uploads.
          if (dir) setPendingUpload({ sessionId, hostLabel, paths: dropped, dir });
        });
      } else {
        const localProfileId = pane.launch.profileId;
        const prof = profilesRef.current.find((p) => p.id === localProfileId);
        const family = shellFamilyFor(prof);
        const text =
          dropped
            .map((p) => quotePathForShell(p, family))
            .filter(Boolean)
            .join(" ") + " ";
        terminals.get(pane.id)?.paste(text);
      }
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, [targetAt, upload, uploadDir]);

  const dropPane = dropTarget?.kind === "pane" ? panes[dropTarget.paneId] : undefined;
  const dropLabel = dropPane
    ? dropPane.launch.kind === "ssh"
      ? dropPane.session && !dropPane.exited
        ? `Upload to ${dropPane.launch.target.user}@${dropPane.launch.target.host}:${dropPane.cwd ?? (dropPane.session && filesPath.current.get(dropPane.session.id)) ?? "~"}`
        : "Not connected"
      : "Paste the file paths"
    : "";

  const filesAvailable = focusedPane?.launch.kind === "ssh";

  return (
    <>
      <div className={styles.root}>
        <div className={styles.header}>
          <Tooltip
            content={sidebar ? "Hide sessions (Ctrl+Shift+B)" : "Show sessions (Ctrl+Shift+B)"}
            relationship="label"
          >
            <Button appearance="subtle" size="small" icon={<PanelLeftRegular />} onClick={toggleSidebar} />
          </Tooltip>
          <TabList
            ref={tabStrip.ref}
            onWheel={tabStrip.onWheel}
            className={styles.tabs}
            size="small"
            selectedValue={showSettings ? null : activeTab}
            onTabSelect={(_, d) => {
              setShowSettings(false);
              ws.selectTab(d.value as string);
            }}
          >
            {tabs.map((t) => {
              const count = leafIds(t.root).length;
              const exited = leafIds(t.root).every((id) => panes[id]?.exited);
              const activity = tabHasActivity(t);
              const title = tabTitle(t);
              return (
                <Menu key={t.id} openOnContext positioning="below-start">
                  <MenuTrigger disableButtonEnhancement>
                    <Tab
                      value={t.id}
                      data-tab-id={t.id}
                      icon={<WindowConsoleRegular />}
                      title={panes[t.focused]?.oscTitle ?? title}
                      onAuxClick={(e) => e.button === 1 && ws.closeTab(t.id)}
                    >
                      <span className={`${styles.tabLabel} ${exited ? styles.exited : ""}`}>
                        {title}
                        {count > 1 && <span className={styles.paneCount}>({count})</span>}
                        {activity && (
                          <span
                            className={styles.activity}
                            role="img"
                            aria-label="New output"
                            title="New output"
                          />
                        )}
                        <span
                          role="button"
                          aria-label={`Close ${title}`}
                          className={styles.close}
                          onClick={(e) => {
                            e.stopPropagation();
                            ws.closeTab(t.id);
                          }}
                        >
                          <DismissRegular fontSize={12} />
                        </span>
                      </span>
                    </Tab>
                  </MenuTrigger>
                  <MenuPopover>
                    <MenuList>
                      <MenuItem
                        icon={<SplitVerticalRegular />}
                        secondaryContent="Alt+Shift+="
                        onClick={() => {
                          const p = panes[t.focused];
                          if (!p) return;
                          ws.selectTab(t.id);
                          ws.split(t.id, t.focused, "row", p.launch);
                        }}
                      >
                        Split right
                      </MenuItem>
                      <MenuItem
                        icon={<SplitHorizontalRegular />}
                        secondaryContent="Alt+Shift+-"
                        onClick={() => {
                          const p = panes[t.focused];
                          if (!p) return;
                          ws.selectTab(t.id);
                          ws.split(t.id, t.focused, "column", p.launch);
                        }}
                      >
                        Split down
                      </MenuItem>
                      <MenuDivider />
                      <MenuItem disabled={tabs.length < 2} onClick={() => ws.closeOtherTabs(t.id)}>
                        Close other tabs
                      </MenuItem>
                      <MenuItem secondaryContent="Ctrl+Shift+W" onClick={() => ws.closeTab(t.id)}>
                        Close tab
                      </MenuItem>
                    </MenuList>
                  </MenuPopover>
                </Menu>
              );
            })}
          </TabList>

          <Menu positioning="below-start">
            <MenuTrigger disableButtonEnhancement>
              <Tooltip content="New tab (Ctrl+Shift+T)" relationship="label">
                <MenuButton appearance="subtle" size="small" icon={<AddRegular />} />
              </Tooltip>
            </MenuTrigger>
            <MenuPopover>
              <MenuList>
                <MenuGroup>
                  <MenuGroupHeader>Shells</MenuGroupHeader>
                  {visibleProfiles.map((p) => (
                    <MenuItem
                      key={p.id}
                      icon={<WindowConsoleRegular />}
                      onClick={() => {
                        setShowSettings(false);
                        ws.openTab(launchFromProfile(p));
                      }}
                    >
                      {p.name}
                    </MenuItem>
                  ))}
                </MenuGroup>
                {savedSessions.length > 0 && (
                  <>
                    <MenuDivider />
                    <MenuGroup>
                      <MenuGroupHeader>Saved sessions</MenuGroupHeader>
                      {[...savedSessions]
                        .sort((a, b) => a.name.localeCompare(b.name))
                        .slice(0, 15)
                        .map((s) => (
                          <MenuItem
                            key={s.id}
                            icon={<WindowConsoleRegular />}
                            onClick={() => openSaved(s, "tab")}
                          >
                            {s.name}
                          </MenuItem>
                        ))}
                    </MenuGroup>
                  </>
                )}
              </MenuList>
            </MenuPopover>
          </Menu>

          {tabStrip.hidden.length > 0 && (
            <Menu
              positioning="below-start"
              checkedValues={{ tab: activeTab && !showSettings ? [activeTab] : [] }}
            >
              <MenuTrigger disableButtonEnhancement>
                <Tooltip content={`All tabs (${tabs.length})`} relationship="label">
                  <span className={styles.allTabs}>
                    <MenuButton appearance="subtle" size="small" icon={<MoreHorizontalRegular />} />
                    {tabs.some((t) => tabStrip.hidden.includes(t.id) && tabHasActivity(t)) && (
                      <span className={`${styles.activity} ${styles.allTabsActivity}`} />
                    )}
                  </span>
                </Tooltip>
              </MenuTrigger>
              <MenuPopover className={styles.allTabsPopover}>
                <MenuList>
                  {tabs.map((t) => {
                    const count = leafIds(t.root).length;
                    return (
                      <MenuItemRadio
                        key={t.id}
                        name="tab"
                        value={t.id}
                        onClick={() => {
                          setShowSettings(false);
                          ws.selectTab(t.id);
                        }}
                      >
                        <span className={styles.menuTabLabel}>
                          {tabTitle(t)}
                          {count > 1 && <span className={styles.paneCount}>({count})</span>}
                          {tabHasActivity(t) && (
                            <span className={styles.activity} role="img" aria-label="New output" />
                          )}
                        </span>
                      </MenuItemRadio>
                    );
                  })}
                </MenuList>
              </MenuPopover>
            </Menu>
          )}

          <div className={styles.spacer} />
          <Tooltip content="Files on the server (Ctrl+Shift+E)" relationship="label">
            <Button
              appearance={filesOpen ? "secondary" : "subtle"}
              size="small"
              icon={<FolderRegular />}
              disabled={!filesAvailable && !filesOpen}
              onClick={() => setDock((d) => (d === "files" ? null : "files"))}
            />
          </Tooltip>
          <Tooltip content="AI assistant (Ctrl+Shift+A)" relationship="label">
            <Button
              appearance={dock === "ai" ? "secondary" : "subtle"}
              size="small"
              icon={<SparkleRegular />}
              onClick={() => setDock((d) => (d === "ai" ? null : "ai"))}
            />
          </Tooltip>
          <Tooltip content="Settings (Ctrl+,)" relationship="label">
            <Button
              appearance={showSettings ? "secondary" : "subtle"}
              size="small"
              icon={<SettingsRegular />}
              onClick={() => setShowSettings((v) => !v)}
            />
          </Tooltip>
        </div>

        <div className={styles.middle}>
          {sidebar && (
            <Sidebar
              width={config.general.sidebar_width}
              onResize={(w) => updateConfig((c) => ({ ...c, general: { ...c.general, sidebar_width: w } }))}
              onOpen={openSaved}
              onQuickConnect={(user, host, port) => {
                setShowSettings(false);
                ws.openTab(launchQuick(user, host, port));
              }}
            />
          )}
          <div className={styles.main}>
            {warnings.length > 0 && (
              <div className={styles.warnings}>
                {warnings.map((w) => (
                  <MessageBar key={w} intent="warning">
                    <MessageBarBody>{w}</MessageBarBody>
                    <MessageBarActions
                      containerAction={
                        <Button
                          appearance="transparent"
                          icon={<DismissRegular />}
                          aria-label="Dismiss"
                          onClick={dismissWarnings}
                        />
                      }
                    />
                  </MessageBar>
                ))}
              </div>
            )}
            <div ref={bodyRef} className={styles.body}>
              <AskAboutSelection.Provider value={askAbout}>
                <PaneArea
                  ws={ws}
                  visible={!showSettings}
                  drop={dropTarget?.kind === "pane" ? { paneId: dropTarget.paneId, label: dropLabel } : null}
                />
              </AskAboutSelection.Provider>
              {tabs.length === 0 && !showSettings && ready && (
                <div className={styles.empty}>
                  <Subtitle2>No open sessions</Subtitle2>
                  <div className={styles.emptyButtons}>
                    {visibleProfiles.map((p) => (
                      <Button
                        key={p.id}
                        icon={<WindowConsoleRegular />}
                        onClick={() => ws.openTab(launchFromProfile(p))}
                      >
                        {p.name}
                      </Button>
                    ))}
                  </div>
                </div>
              )}
              {showSettings && (
                <SettingsPage
                  key={settingsSection ?? "general"}
                  initialSection={settingsSection}
                  onClose={() => {
                    setShowSettings(false);
                    setSettingsSection(undefined);
                  }}
                />
              )}
            </div>
            {transfers.panelOpen && <TransfersPanel />}
          </div>
          {filesOpen && !showSettings && (
            <FilesPanel
              pane={focusedPane}
              width={filesWidth}
              dropping={dropTarget?.kind === "files"}
              onResize={(w) => {
                setFilesWidth(w);
                try {
                  localStorage.setItem(FILES_WIDTH_KEY, String(w));
                } catch {
                  // Not remembered; fine.
                }
              }}
              onClose={() => setDock(null)}
              onPathChange={(id, path) => filesPath.current.set(id, path)}
            />
          )}
          {dock === "ai" && !showSettings && (
            <AssistantPanel
              width={filesWidth}
              onResize={(w) => {
                setFilesWidth(w);
                try {
                  localStorage.setItem(FILES_WIDTH_KEY, String(w));
                } catch {
                  // Not remembered; fine.
                }
              }}
              onClose={() => setDock(null)}
              sessionProvider={sessionProvider}
              onOpenSettings={() => {
                setSettingsSection("ai");
                setShowSettings(true);
              }}
            />
          )}
        </div>

        <div className={styles.status}>
          <Caption1>
            {showSettings ? "Settings" : focusedPane ? paneStatus(focusedPane) : "HikariTerm"}
          </Caption1>
          <div className={styles.statusRight}>
            <Caption1>
              {!showSettings && focusedPane?.cols ? `${focusedPane.cols} × ${focusedPane.rows}` : ""}
            </Caption1>
            <McpStatusButton
              onOpenSettings={() => {
                setSettingsSection("mcp");
                setShowSettings(true);
              }}
            />
            <TransfersButton />
            <UpdateButton
              onOpen={() => {
                setSettingsSection("about");
                setShowSettings(true);
              }}
            />
          </div>
        </div>
      </div>

      <Dialog open={pendingUpload !== null} onOpenChange={(_, d) => !d.open && setPendingUpload(null)}>
        <DialogSurface style={{ maxWidth: 480 }}>
          <DialogBody>
            <DialogTitle>
              Upload {pendingUpload?.paths.length} item{pendingUpload?.paths.length === 1 ? "" : "s"}?
            </DialogTitle>
            <DialogContent>
              <p style={{ marginTop: 0 }}>
                Upload to <strong>{pendingUpload?.hostLabel}</strong> in folder{" "}
                <code>{pendingUpload?.dir}</code>?
              </p>
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={() => setPendingUpload(null)}>
                Cancel
              </Button>
              <Button
                appearance="primary"
                onClick={() => {
                  if (pendingUpload) {
                    void upload(pendingUpload.sessionId, pendingUpload.paths, pendingUpload.dir);
                  }
                  setPendingUpload(null);
                }}
              >
                Upload
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>

      <Dialog open={launchError !== null} onOpenChange={(_, d) => !d.open && setLaunchError(null)}>
        <DialogSurface style={{ maxWidth: 460 }}>
          <DialogBody>
            <DialogTitle>Could not open session</DialogTitle>
            <DialogContent>{launchError}</DialogContent>
            <DialogActions>
              <Button appearance="primary" onClick={() => setLaunchError(null)}>
                OK
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </>
  );
}

/** Status-bar button that shows transfer activity and opens the panel. */
function TransfersButton() {
  const { transfers, active, panelOpen, setPanelOpen } = useTransfers();
  if (transfers.length === 0 && !panelOpen) return null;
  const running = transfers.filter((t) => !isFinished(t));
  const total = running.reduce((n, t) => n + t.total, 0);
  const done = running.reduce((n, t) => n + t.bytes, 0);
  const pct = total > 0 ? Math.floor((done / total) * 100) : 0;
  return (
    <Button
      size="small"
      appearance={panelOpen ? "secondary" : "subtle"}
      icon={<ArrowSwapRegular />}
      onClick={() => setPanelOpen(!panelOpen)}
    >
      {active ? `${active} transferring · ${pct}%` : "Transfers"}
    </Button>
  );
}
