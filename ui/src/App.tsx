import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import {
  Button,
  Caption1,
  FluentProvider,
  makeStyles,
  Menu,
  MenuButton,
  MenuItem,
  MenuList,
  MenuPopover,
  MenuTrigger,
  Subtitle2,
  Tab,
  TabList,
  tokens,
  Tooltip,
  webDarkTheme,
  webLightTheme,
} from "@fluentui/react-components";
import { AddRegular, DismissRegular, WindowConsoleRegular } from "@fluentui/react-icons";
import { api, type SessionInfo, type ShellProfile } from "./api";
import { TerminalView } from "./TerminalView";

interface TabState {
  key: string;
  profile: ShellProfile;
  /** Title set by the shell through an OSC escape sequence, if any. */
  oscTitle?: string;
  session?: SessionInfo;
  exited: boolean;
  exitCode?: number | null;
  cols?: number;
  rows?: number;
}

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
  tabLabel: { display: "inline-flex", alignItems: "center", gap: "6px" },
  exited: { opacity: 0.55, fontStyle: "italic" },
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
  emptyButtons: { display: "flex", flexWrap: "wrap", gap: "8px", justifyContent: "center" },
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

const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
function usePrefersDark() {
  return useSyncExternalStore(
    (cb) => {
      darkQuery.addEventListener("change", cb);
      return () => darkQuery.removeEventListener("change", cb);
    },
    () => darkQuery.matches,
  );
}

export function App() {
  const styles = useStyles();
  const dark = usePrefersDark();
  const [shells, setShells] = useState<ShellProfile[]>([]);
  const [tabs, setTabs] = useState<TabState[]>([]);
  const [activeKey, setActiveKey] = useState<string | null>(null);

  const tabsRef = useRef(tabs);
  tabsRef.current = tabs;
  const activeRef = useRef(activeKey);
  activeRef.current = activeKey;

  const updateTab = useCallback((key: string, patch: Partial<TabState>) => {
    setTabs((ts) => ts.map((t) => (t.key === key ? { ...t, ...patch } : t)));
  }, []);

  const openTab = useCallback((profile: ShellProfile) => {
    // A UUID rather than a counter, so keys stay unique across hot reloads.
    const key = crypto.randomUUID();
    setTabs((ts) => [...ts, { key, profile, exited: false }]);
    setActiveKey(key);
  }, []);

  const closeTab = useCallback((key: string) => {
    const ts = tabsRef.current;
    const idx = ts.findIndex((t) => t.key === key);
    if (idx < 0) return;
    const rest = ts.filter((t) => t.key !== key);
    setTabs(rest);
    if (activeRef.current === key) {
      setActiveKey(rest[Math.min(idx, rest.length - 1)]?.key ?? null);
    }
  }, []);

  // Load shells and open the default one on startup.
  useEffect(() => {
    api
      .listShells()
      .then((list) => {
        setShells(list);
        if (list[0]) openTab(list[0]);
      })
      .catch((e) => console.error("listShells failed", e));
  }, [openTab]);

  // App-wide keyboard shortcuts.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const ts = tabsRef.current;
      const cur = ts.findIndex((t) => t.key === activeRef.current);
      if (e.ctrlKey && e.key === "Tab" && ts.length > 0) {
        const next = (cur + (e.shiftKey ? -1 : 1) + ts.length) % ts.length;
        setActiveKey(ts[next].key);
      } else if (e.ctrlKey && e.shiftKey && e.key.toUpperCase() === "T") {
        const p = ts[cur]?.profile ?? shells[0];
        if (p) openTab(p);
      } else if (e.ctrlKey && e.shiftKey && e.key.toUpperCase() === "W") {
        if (activeRef.current) closeTab(activeRef.current);
      } else {
        return;
      }
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [shells, openTab, closeTab]);

  const active = useMemo(() => tabs.find((t) => t.key === activeKey), [tabs, activeKey]);

  return (
    // Layout lives on an inner div: Fluent copies the provider's className onto
    // its portal container (tooltips, menus), which would then cover the window.
    <FluentProvider theme={dark ? webDarkTheme : webLightTheme} style={{ height: "100%" }}>
      <div className={styles.root}>
        <div className={styles.header}>
          <TabList
            className={styles.tabs}
            size="small"
            selectedValue={activeKey}
            onTabSelect={(_, d) => setActiveKey(d.value as string)}
          >
            {tabs.map((t) => (
              <Tooltip key={t.key} content={t.oscTitle ?? t.profile.command} relationship="description">
                <Tab
                  value={t.key}
                  icon={<WindowConsoleRegular />}
                  onAuxClick={(e) => e.button === 1 && closeTab(t.key)}
                >
                  <span className={`${styles.tabLabel} ${t.exited ? styles.exited : ""}`}>
                    {t.profile.name}
                    <span
                      role="button"
                      aria-label={`Close ${t.profile.name}`}
                      className={styles.close}
                      onClick={(e) => {
                        e.stopPropagation();
                        closeTab(t.key);
                      }}
                    >
                      <DismissRegular fontSize={12} />
                    </span>
                  </span>
                </Tab>
              </Tooltip>
            ))}
          </TabList>

          <Menu positioning="below-start">
            <MenuTrigger disableButtonEnhancement>
              <Tooltip content="New tab (Ctrl+Shift+T)" relationship="label">
                <MenuButton appearance="subtle" size="small" icon={<AddRegular />} />
              </Tooltip>
            </MenuTrigger>
            <MenuPopover>
              <MenuList>
                {shells.map((s) => (
                  <MenuItem key={s.id} icon={<WindowConsoleRegular />} onClick={() => openTab(s)}>
                    {s.name}
                  </MenuItem>
                ))}
              </MenuList>
            </MenuPopover>
          </Menu>
        </div>

        <div className={styles.body}>
          {tabs.map((t) => (
            <TerminalView
              key={t.key}
              profile={t.profile}
              active={t.key === activeKey}
              dark={dark}
              onOpened={(session) => updateTab(t.key, { session })}
              onExit={(exitCode) => updateTab(t.key, { exited: true, exitCode })}
              onTitle={(oscTitle) => updateTab(t.key, { oscTitle })}
              onSize={(cols, rows) => updateTab(t.key, { cols, rows })}
            />
          ))}
          {tabs.length === 0 && (
            <div className={styles.empty}>
              <Subtitle2>No open sessions</Subtitle2>
              <div className={styles.emptyButtons}>
                {shells.map((s) => (
                  <Button key={s.id} icon={<WindowConsoleRegular />} onClick={() => openTab(s)}>
                    {s.name}
                  </Button>
                ))}
              </div>
            </div>
          )}
        </div>

        <div className={styles.status}>
          <Caption1>
            {active
              ? `${active.profile.name} · ${active.session?.kind ?? "starting"}${
                  active.exited ? ` · exited${active.exitCode != null ? ` (${active.exitCode})` : ""}` : ""
                }`
              : "HikariTerm"}
          </Caption1>
          <Caption1>{active?.cols ? `${active.cols} × ${active.rows}` : ""}</Caption1>
        </div>
      </div>
    </FluentProvider>
  );
}
