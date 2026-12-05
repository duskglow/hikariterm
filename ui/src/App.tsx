import { useCallback, useEffect, useRef, useState } from "react";
import {
  Button,
  Caption1,
  FluentProvider,
  makeStyles,
  Menu,
  MenuButton,
  MenuDivider,
  MenuGroup,
  MenuGroupHeader,
  MenuItem,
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
  DismissRegular,
  PanelLeftRegular,
  SettingsRegular,
  SplitHorizontalRegular,
  SplitVerticalRegular,
  WindowConsoleRegular,
} from "@fluentui/react-icons";
import { SettingsProvider, useSettings } from "./config/store";
import type { LocalConnection, Profile, SavedSession, SessionTree } from "./config/types";
import { isSsh, targetFor } from "./config/ssh";
import type { Launch } from "./TerminalView";
import { leafIds, type SplitDir } from "./panes";
import { matchShortcut } from "./shortcuts";
import { autoDirFor, useWorkspace, type PaneState, type TabState } from "./workspace";
import { PaneArea } from "./components/PaneArea";
import { PromptHost } from "./components/PromptHost";
import { SettingsPage } from "./components/SettingsPage";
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
  const styles = useStyles();
  const settings = useSettings();
  const { ready, config, dark, visibleProfiles, defaultProfile, updateConfig, warnings, dismissWarnings } =
    settings;
  const ws = useWorkspace();
  const { tabs, panes, activeTab } = ws.state;
  const [showSettings, setShowSettings] = useState(false);
  const bodyRef = useRef<HTMLDivElement>(null);

  const active = tabs.find((t) => t.id === activeTab);
  const focusedPane = active ? panes[active.focused] : undefined;
  const sidebar = config.general.show_sidebar;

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
      const body = bodyRef.current;
      const d = dir === "auto" ? autoDirFor(tab, body?.clientWidth ?? 1, body?.clientHeight ?? 1) : dir;
      ws.split(tab.id, tab.focused, d, launch ?? from.launch);
    },
    [ws],
  );

  const openSaved = useCallback(
    (s: SavedSession, where: OpenWhere) => {
      setShowSettings(false);
      const launch = launchFromSaved(s, settings.tree);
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
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const action = matchShortcut(e);
      if (!action) return;
      e.preventDefault();
      e.stopPropagation();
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
        case "open-settings":
          setShowSettings((v) => !v);
          break;
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [ws, split, defaultProfile, showSettings, toggleSidebar]);

  const tabTitle = (t: TabState) => {
    const p = panes[t.focused];
    return p?.launch.title ?? "Terminal";
  };

  const savedSessions = settings.tree.sessions;

  return (
    // Layout lives on an inner div: Fluent copies the provider's className onto
    // its portal container (tooltips, menus), which would then cover the window.
    <FluentProvider theme={dark ? webDarkTheme : webLightTheme} style={{ height: "100%" }}>
      <div className={styles.root}>
        <div className={styles.header}>
          <Tooltip
            content={sidebar ? "Hide sessions (Ctrl+Shift+B)" : "Show sessions (Ctrl+Shift+B)"}
            relationship="label"
          >
            <Button appearance="subtle" size="small" icon={<PanelLeftRegular />} onClick={toggleSidebar} />
          </Tooltip>
          <TabList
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
              const title = tabTitle(t);
              return (
                <Menu key={t.id} openOnContext positioning="below-start">
                  <MenuTrigger disableButtonEnhancement>
                    <Tab
                      value={t.id}
                      icon={<WindowConsoleRegular />}
                      title={panes[t.focused]?.oscTitle ?? title}
                      onAuxClick={(e) => e.button === 1 && ws.closeTab(t.id)}
                    >
                      <span className={`${styles.tabLabel} ${exited ? styles.exited : ""}`}>
                        {title}
                        {count > 1 && <span className={styles.paneCount}>({count})</span>}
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
                          ws.selectTab(t.id);
                          ws.split(t.id, t.focused, "row", panes[t.focused].launch);
                        }}
                      >
                        Split right
                      </MenuItem>
                      <MenuItem
                        icon={<SplitHorizontalRegular />}
                        secondaryContent="Alt+Shift+-"
                        onClick={() => {
                          ws.selectTab(t.id);
                          ws.split(t.id, t.focused, "column", panes[t.focused].launch);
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

          <div className={styles.spacer} />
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
              <PaneArea ws={ws} visible={!showSettings} />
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
              {showSettings && <SettingsPage onClose={() => setShowSettings(false)} />}
            </div>
          </div>
        </div>

        <div className={styles.status}>
          <Caption1>
            {showSettings ? "Settings" : focusedPane ? paneStatus(focusedPane) : "HikariTerm"}
          </Caption1>
          <Caption1>
            {!showSettings && focusedPane?.cols ? `${focusedPane.cols} × ${focusedPane.rows}` : ""}
          </Caption1>
        </div>
      </div>
      <PromptHost />
    </FluentProvider>
  );
}
