import { memo, useMemo, useRef } from "react";
import { makeStyles, tokens } from "@fluentui/react-components";
import { TerminalView } from "../TerminalView";
import { layout, type Divider, type Rect } from "../panes";
import { useSettings } from "../config/store";
import { resolveForSession } from "../config/resolve";
import { findScheme, toXtermTheme } from "../config/schemes";
import type { PaneState, Workspace, WorkspaceActions } from "../workspace";

const useStyles = makeStyles({
  area: { position: "absolute", inset: 0, overflow: "hidden" },
  slot: { position: "absolute", overflow: "hidden" },
  dropOverlay: {
    position: "absolute",
    inset: 0,
    zIndex: 4,
    pointerEvents: "none",
    display: "flex",
    alignItems: "flex-end",
    justifyContent: "center",
    paddingBottom: "24px",
    outline: `2px dashed ${tokens.colorBrandStroke1}`,
    outlineOffset: "-6px",
    backgroundColor: "rgba(80, 140, 255, 0.08)",
  },
  dropLabel: {
    padding: "6px 12px",
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground1,
    boxShadow: tokens.shadow8,
  },
  focusRing: {
    position: "absolute",
    pointerEvents: "none",
    boxShadow: `inset 0 0 0 1px ${tokens.colorBrandStroke1}`,
    zIndex: 2,
  },
  divider: {
    position: "absolute",
    zIndex: 3,
    // Wide hit area with a 1px visible line in the middle.
    "::after": {
      content: '""',
      position: "absolute",
      backgroundColor: tokens.colorNeutralStroke1,
    },
    ":hover::after": { backgroundColor: tokens.colorBrandStroke1 },
  },
  dividerRow: {
    width: "7px",
    marginLeft: "-3px",
    cursor: "col-resize",
    "::after": { left: "3px", top: 0, bottom: 0, width: "1px" },
  },
  dividerColumn: {
    height: "7px",
    marginTop: "-3px",
    cursor: "row-resize",
    "::after": { top: "3px", left: 0, right: 0, height: "1px" },
  },
});

const pct = (r: Rect) => ({
  left: `${r.x * 100}%`,
  top: `${r.y * 100}%`,
  width: `${r.w * 100}%`,
  height: `${r.h * 100}%`,
});

interface PaneAreaProps {
  ws: Workspace;
  /** False while the settings page covers the workspace. */
  visible: boolean;
  /** Pane files are being dragged over, with a description of what a drop does. */
  drop?: { paneId: string; label: string } | null;
}

export function PaneArea({ ws, visible, drop }: PaneAreaProps) {
  const styles = useStyles();
  const areaRef = useRef<HTMLDivElement>(null);
  const { tabs, panes, activeTab } = ws.state;

  const layouts = useMemo(() => tabs.map((t) => ({ tab: t, ...layout(t.root) })), [tabs]);

  const startDrag = (tabId: string, d: Divider) => (e: React.PointerEvent<HTMLDivElement>) => {
    const area = areaRef.current;
    if (!area) return;
    e.preventDefault();
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const box = area.getBoundingClientRect();
    const onMove = (ev: PointerEvent) => {
      const ratio =
        d.dir === "row"
          ? ((ev.clientX - box.left) / box.width - d.area.x) / d.area.w
          : ((ev.clientY - box.top) / box.height - d.area.y) / d.area.h;
      ws.setRatio(tabId, d.splitId, ratio);
    };
    const onUp = () => {
      el.removeEventListener("pointermove", onMove);
      el.removeEventListener("pointerup", onUp);
    };
    el.addEventListener("pointermove", onMove);
    el.addEventListener("pointerup", onUp);
  };

  return (
    <div ref={areaRef} className={styles.area}>
      {layouts.flatMap(({ tab, panes: rects }) =>
        [...rects].map(([paneId, rect]) => {
          const pane = panes[paneId];
          if (!pane) return null;
          const shown = visible && tab.id === activeTab;
          return (
            <div
              key={paneId}
              className={styles.slot}
              data-pane-id={paneId}
              style={{ ...pct(rect), visibility: shown ? "visible" : "hidden" }}
            >
              <PaneHost pane={pane} visible={shown} focused={tab.focused === paneId} actions={ws.actions} />
              {drop?.paneId === paneId && (
                <div className={styles.dropOverlay}>
                  <span className={styles.dropLabel}>{drop.label}</span>
                </div>
              )}
            </div>
          );
        }),
      )}
      {layouts
        .filter(({ tab }) => visible && tab.id === activeTab)
        .map(({ tab, panes: rects, dividers }) => (
          <div key={tab.id}>
            {rects.size > 1 && rects.get(tab.focused) && (
              <div className={styles.focusRing} style={pct(rects.get(tab.focused)!)} />
            )}
            {dividers.map((d) => (
              <div
                key={d.splitId}
                role="separator"
                aria-orientation={d.dir === "row" ? "vertical" : "horizontal"}
                className={`${styles.divider} ${d.dir === "row" ? styles.dividerRow : styles.dividerColumn}`}
                style={
                  d.dir === "row"
                    ? { left: `${d.line.x * 100}%`, top: `${d.line.y * 100}%`, height: `${d.line.h * 100}%` }
                    : { top: `${d.line.y * 100}%`, left: `${d.line.x * 100}%`, width: `${d.line.w * 100}%` }
                }
                onPointerDown={startDrag(tab.id, d)}
              />
            ))}
          </div>
        ))}
    </div>
  );
}

interface PaneHostProps {
  pane: PaneState;
  visible: boolean;
  focused: boolean;
  actions: WorkspaceActions;
}

/** Resolves a pane's settings and theme; memoized so terminals only update on real changes. */
const PaneHost = memo(function PaneHost({ pane, visible, focused, actions: ws }: PaneHostProps) {
  const { config, tree, dark } = useSettings();
  const savedId = pane.launch.savedSessionId;
  const settings = useMemo(
    () => resolveForSession(config.terminal, tree, savedId).values,
    [config.terminal, tree, savedId],
  );
  const theme = useMemo(
    () => toXtermTheme(findScheme(settings.color_scheme, config.color_schemes, dark)),
    [settings.color_scheme, config.color_schemes, dark],
  );
  const id = pane.id;
  return (
    <TerminalView
      // A new generation remounts the view, which starts a fresh session.
      key={pane.generation}
      launch={pane.launch}
      settings={settings}
      theme={theme}
      visible={visible}
      focused={focused}
      onFocus={() => ws.focusPane(id)}
      onOpened={(session) => ws.updatePane(id, { session })}
      onExit={(exitCode) => ws.updatePane(id, { exited: true, exitCode })}
      onTitle={(oscTitle) => ws.updatePane(id, { oscTitle })}
      onSize={(cols, rows) => ws.updatePane(id, { cols, rows })}
      onRestart={() => ws.restartPane(id)}
      onCwd={(cwd) => ws.updatePane(id, { cwd })}
    />
  );
});
