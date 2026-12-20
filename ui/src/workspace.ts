import { useMemo, useReducer } from "react";
import type { SessionInfo } from "./api";
import type { Launch } from "./TerminalView";
import {
  autoSplitDir,
  layout,
  leaf,
  leafIds,
  neighbor,
  removePane,
  setRatio,
  splitPane,
  type Direction,
  type PaneNode,
  type SplitDir,
} from "./panes";

export interface PaneState {
  id: string;
  launch: Launch;
  session?: SessionInfo;
  exited: boolean;
  exitCode?: number | null;
  oscTitle?: string;
  cols?: number;
  rows?: number;
  /** Bumped to start the session again in the same pane. */
  generation: number;
  /** Folder the shell last reported (OSC 7). */
  cwd?: string;
  /** New output arrived while the pane was hidden. */
  activity?: boolean;
}

export interface TabState {
  id: string;
  root: PaneNode;
  focused: string;
}

export interface WorkspaceState {
  tabs: TabState[];
  panes: Record<string, PaneState>;
  activeTab: string | null;
}

type Action =
  | { type: "open-tab"; launch: Launch }
  | { type: "close-tab"; tabId: string }
  | { type: "close-other-tabs"; tabId: string }
  | { type: "close-pane"; paneId: string }
  | { type: "split"; tabId: string; paneId: string; dir: SplitDir; launch: Launch }
  | { type: "focus-pane"; paneId: string }
  | { type: "move-focus"; dir: Direction }
  | { type: "select-tab"; tabId: string }
  | { type: "cycle-tab"; delta: number }
  | { type: "set-ratio"; tabId: string; splitId: string; ratio: number }
  | { type: "update-pane"; paneId: string; patch: Partial<PaneState> }
  | { type: "restart-pane"; paneId: string };

const uid = () => crypto.randomUUID();

function newPane(launch: Launch): PaneState {
  return { id: uid(), launch, exited: false, generation: 0 };
}

function tabOf(s: WorkspaceState, paneId: string): TabState | undefined {
  return s.tabs.find((t) => leafIds(t.root).includes(paneId));
}

function withoutPanes(panes: Record<string, PaneState>, ids: string[]) {
  const next = { ...panes };
  for (const id of ids) delete next[id];
  return next;
}

function removeTab(s: WorkspaceState, tabId: string): WorkspaceState {
  const idx = s.tabs.findIndex((t) => t.id === tabId);
  if (idx < 0) return s;
  const tabs = s.tabs.filter((t) => t.id !== tabId);
  const activeTab = s.activeTab === tabId ? (tabs[Math.min(idx, tabs.length - 1)]?.id ?? null) : s.activeTab;
  return { tabs, activeTab, panes: withoutPanes(s.panes, leafIds(s.tabs[idx].root)) };
}

function reducer(s: WorkspaceState, a: Action): WorkspaceState {
  switch (a.type) {
    case "open-tab": {
      const pane = newPane(a.launch);
      const tab: TabState = { id: uid(), root: leaf(pane.id), focused: pane.id };
      return { tabs: [...s.tabs, tab], activeTab: tab.id, panes: { ...s.panes, [pane.id]: pane } };
    }
    case "close-tab":
      return removeTab(s, a.tabId);
    case "close-other-tabs": {
      const keep = s.tabs.find((t) => t.id === a.tabId);
      if (!keep) return s;
      const gone = s.tabs.filter((t) => t.id !== a.tabId).flatMap((t) => leafIds(t.root));
      return { tabs: [keep], activeTab: keep.id, panes: withoutPanes(s.panes, gone) };
    }
    case "close-pane": {
      const tab = tabOf(s, a.paneId);
      if (!tab) return s;
      const root = removePane(tab.root, a.paneId);
      if (!root) return removeTab(s, tab.id);
      const ids = leafIds(root);
      const focused = tab.focused === a.paneId ? ids[0] : tab.focused;
      return {
        ...s,
        tabs: s.tabs.map((t) => (t.id === tab.id ? { ...t, root, focused } : t)),
        panes: withoutPanes(s.panes, [a.paneId]),
      };
    }
    case "split": {
      const targetTab = s.tabs.find((t) => t.id === a.tabId);
      if (!targetTab || !leafIds(targetTab.root).includes(a.paneId)) return s;
      const pane = newPane(a.launch);
      return {
        ...s,
        activeTab: a.tabId,
        tabs: s.tabs.map((t) =>
          t.id === a.tabId
            ? { ...t, root: splitPane(t.root, a.paneId, pane.id, a.dir, uid()), focused: pane.id }
            : t,
        ),
        panes: { ...s.panes, [pane.id]: pane },
      };
    }
    case "focus-pane": {
      const tab = tabOf(s, a.paneId);
      if (!tab || (tab.focused === a.paneId && s.activeTab === tab.id)) return s;
      return {
        ...s,
        activeTab: tab.id,
        tabs: s.tabs.map((t) => (t.id === tab.id ? { ...t, focused: a.paneId } : t)),
      };
    }
    case "move-focus": {
      const tab = s.tabs.find((t) => t.id === s.activeTab);
      const next = tab && neighbor(tab.root, tab.focused, a.dir);
      return next ? reducer(s, { type: "focus-pane", paneId: next }) : s;
    }
    case "select-tab":
      return s.tabs.some((t) => t.id === a.tabId) ? { ...s, activeTab: a.tabId } : s;
    case "cycle-tab": {
      if (s.tabs.length === 0) return s;
      const cur = s.tabs.findIndex((t) => t.id === s.activeTab);
      const next = (cur + a.delta + s.tabs.length) % s.tabs.length;
      return { ...s, activeTab: s.tabs[next].id };
    }
    case "set-ratio":
      return {
        ...s,
        tabs: s.tabs.map((t) =>
          t.id === a.tabId ? { ...t, root: setRatio(t.root, a.splitId, a.ratio) } : t,
        ),
      };
    case "update-pane": {
      const p = s.panes[a.paneId];
      return p ? { ...s, panes: { ...s.panes, [a.paneId]: { ...p, ...a.patch } } } : s;
    }
    case "restart-pane": {
      const p = s.panes[a.paneId];
      if (!p) return s;
      const fresh: PaneState = { id: p.id, launch: p.launch, exited: false, generation: p.generation + 1 };
      return { ...s, panes: { ...s.panes, [a.paneId]: fresh } };
    }
  }
}

export function useWorkspace() {
  const [state, dispatch] = useReducer(reducer, { tabs: [], panes: {}, activeTab: null });

  const actions = useMemo(
    () => ({
      openTab: (launch: Launch) => dispatch({ type: "open-tab", launch }),
      closeTab: (tabId: string) => dispatch({ type: "close-tab", tabId }),
      closeOtherTabs: (tabId: string) => dispatch({ type: "close-other-tabs", tabId }),
      closePane: (paneId: string) => dispatch({ type: "close-pane", paneId }),
      split: (tabId: string, paneId: string, dir: SplitDir, launch: Launch) =>
        dispatch({ type: "split", tabId, paneId, dir, launch }),
      focusPane: (paneId: string) => dispatch({ type: "focus-pane", paneId }),
      moveFocus: (dir: Direction) => dispatch({ type: "move-focus", dir }),
      selectTab: (tabId: string) => dispatch({ type: "select-tab", tabId }),
      cycleTab: (delta: number) => dispatch({ type: "cycle-tab", delta }),
      setRatio: (tabId: string, splitId: string, ratio: number) =>
        dispatch({ type: "set-ratio", tabId, splitId, ratio }),
      updatePane: (paneId: string, patch: Partial<PaneState>) =>
        dispatch({ type: "update-pane", paneId, patch }),
      restartPane: (paneId: string) => dispatch({ type: "restart-pane", paneId }),
    }),
    [],
  );

  // `actions` is a stable object, safe to pass to memoized components.
  return { state, actions, ...actions };
}

export type WorkspaceActions = ReturnType<typeof useWorkspace>["actions"];

/** Split direction for "auto": split along the focused pane's longer side. */
export function autoDirFor(tab: TabState, widthPx: number, heightPx: number): SplitDir {
  const rect = layout(tab.root).panes.get(tab.focused) ?? { x: 0, y: 0, w: 1, h: 1 };
  return autoSplitDir(rect, widthPx, heightPx);
}

export type Workspace = ReturnType<typeof useWorkspace>;
