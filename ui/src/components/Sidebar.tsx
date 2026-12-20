import { useMemo, useState, type ReactElement } from "react";
import {
  Button,
  makeStyles,
  Menu,
  MenuDivider,
  MenuItem,
  MenuList,
  MenuPopover,
  MenuTrigger,
  SearchBox,
  tokens,
  Tooltip,
  Tree,
  TreeItem,
  TreeItemLayout,
  type TreeItemValue,
} from "@fluentui/react-components";
import {
  CopyRegular,
  DeleteRegular,
  EditRegular,
  FolderAddRegular,
  FolderOpenRegular,
  FolderRegular,
  OptionsRegular,
  SplitHorizontalRegular,
  SplitVerticalRegular,
  TabAddRegular,
  WindowConsoleRegular,
  AddRegular,
  ServerRegular,
  PlugConnectedRegular,
} from "@fluentui/react-icons";
import { Input } from "@fluentui/react-components";
import { api } from "../api";
import { new_id } from "../config/ids";
import { parseQuickConnect } from "../config/ssh";
import { useSettings } from "../config/store";
import type { Folder, SavedSession, SessionTree } from "../config/types";
import {
  ConfirmDialog,
  FolderDialog,
  OverridesDialog,
  SessionDialog,
  type ConfirmRequest,
  type OverrideTarget,
} from "./dialogs";

export type OpenWhere = "tab" | "right" | "down";

const useStyles = makeStyles({
  root: {
    position: "relative",
    display: "flex",
    flexDirection: "column",
    minWidth: 0,
    flexShrink: 0,
    backgroundColor: tokens.colorNeutralBackground2,
    borderRight: `1px solid ${tokens.colorNeutralStroke2}`,
  },
  head: { display: "flex", alignItems: "center", gap: "2px", padding: "8px 8px 4px" },
  title: { flexGrow: 1, fontWeight: tokens.fontWeightSemibold, paddingLeft: "4px" },
  search: { margin: "4px 8px 6px", minWidth: 0, maxWidth: "none" },
  tree: { overflowY: "auto", flexGrow: 1, paddingBottom: "12px" },
  empty: { padding: "12px 16px", color: tokens.colorNeutralForeground3 },
  itemName: { overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", display: "block" },
  grip: {
    position: "absolute",
    top: 0,
    bottom: 0,
    right: "-3px",
    width: "6px",
    cursor: "col-resize",
    zIndex: 5,
    ":hover": { backgroundColor: tokens.colorBrandStroke1 },
  },
});

interface SidebarProps {
  width: number;
  onResize: (width: number) => void;
  onOpen: (session: SavedSession, where: OpenWhere) => void;
  /** Opens an unsaved SSH connection typed into the quick-connect box. */
  onQuickConnect: (user: string, host: string, port: number) => void;
}

/** Quick-connect box: `user@host[:port]`, Enter connects. */
function QuickConnect({ onConnect }: { onConnect: SidebarProps["onQuickConnect"] }) {
  const [text, setText] = useState("");
  const parsed = parseQuickConnect(text);
  const go = () => {
    if (!parsed) return;
    onConnect(parsed.user, parsed.host, parsed.port);
    setText("");
  };
  return (
    <Input
      size="small"
      style={{ margin: "0 8px 6px", minWidth: 0 }}
      placeholder="Quick connect: user@host:port"
      aria-label="Quick connect"
      value={text}
      onChange={(_, d) => setText(d.value)}
      onKeyDown={(e) => e.key === "Enter" && go()}
      contentAfter={
        <Button
          appearance="transparent"
          size="small"
          icon={<PlugConnectedRegular />}
          aria-label="Connect"
          disabled={!parsed}
          onClick={go}
        />
      }
    />
  );
}

/** One-line summary of where a saved session goes, for its tooltip. */
function describe(s: SavedSession, profileName: (id: string) => string): string {
  const c = s.connection;
  if (c.type === "ssh") return `${c.user}@${c.host}${c.port !== 22 ? `:${c.port}` : ""}`;
  return `${profileName(c.profile)}${c.cwd ? ` · ${c.cwd}` : ""}`;
}

function byName<T extends { name: string }>(a: T, b: T) {
  return a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true });
}

/** A folder plus everything inside it. */
function descendants(tree: SessionTree, folderId: string) {
  const folders = new Set([folderId]);
  let grew = true;
  while (grew) {
    grew = false;
    for (const f of tree.folders) {
      if (f.parent && folders.has(f.parent) && !folders.has(f.id)) {
        folders.add(f.id);
        grew = true;
      }
    }
  }
  const sessions = tree.sessions.filter((s) => s.folder && folders.has(s.folder));
  return { folders, sessions };
}

const EXPANDED_KEY = "hikariterm.sidebar.expanded";
function loadExpanded(): Set<TreeItemValue> {
  try {
    return new Set(JSON.parse(localStorage.getItem(EXPANDED_KEY) ?? "[]"));
  } catch {
    return new Set();
  }
}

export function Sidebar({ width, onResize, onOpen, onQuickConnect }: SidebarProps) {
  const styles = useStyles();
  const { tree, updateTree, visibleProfiles } = useSettings();
  const [query, setQuery] = useState("");
  const [expanded, setExpanded] = useState<Set<TreeItemValue>>(loadExpanded);
  const [sessionDialog, setSessionDialog] = useState<Partial<SavedSession> | null>(null);
  const [folderDialog, setFolderDialog] = useState<Partial<Folder> | null>(null);
  const [overrides, setOverrides] = useState<OverrideTarget>(null);
  const [confirm, setConfirm] = useState<ConfirmRequest | null>(null);

  const setOpen = (next: Set<TreeItemValue>) => {
    setExpanded(next);
    try {
      localStorage.setItem(EXPANDED_KEY, JSON.stringify([...next]));
    } catch {
      // Storage unavailable; the tree just won't remember.
    }
  };

  const profileName = (id: string) => visibleProfiles.find((p) => p.id === id)?.name ?? id;

  const deleteSession = (s: SavedSession) =>
    setConfirm({
      title: "Delete session?",
      message: `“${s.name}” will be removed from your saved sessions. Open tabs are not affected.`,
      confirmLabel: "Delete",
      onConfirm: () => {
        if (s.connection.type === "ssh") void api.forgetPassword(s.id).catch(() => {});
        updateTree((t) => ({
          ...t,
          sessions: t.sessions
            .filter((x) => x.id !== s.id)
            .map((x) =>
              x.connection.type === "ssh" && x.connection.jump === s.id
                ? { ...x, connection: { ...x.connection, jump: undefined } }
                : x,
            ),
        }));
      },
    });

  const deleteFolder = (f: Folder) => {
    const { folders, sessions } = descendants(tree, f.id);
    const inside = [
      folders.size > 1 ? `${folders.size - 1} folder${folders.size > 2 ? "s" : ""}` : "",
      sessions.length ? `${sessions.length} session${sessions.length > 1 ? "s" : ""}` : "",
    ]
      .filter(Boolean)
      .join(" and ");
    setConfirm({
      title: "Delete folder?",
      message: inside
        ? `“${f.name}” and the ${inside} inside it will be deleted.`
        : `The empty folder “${f.name}” will be deleted.`,
      confirmLabel: "Delete",
      onConfirm: () =>
        updateTree((t) => {
          const fresh = descendants(t, f.id);
          const removedIds = new Set(fresh.sessions.map((x) => x.id));
          for (const s of fresh.sessions) {
            if (s.connection.type === "ssh") void api.forgetPassword(s.id).catch(() => {});
          }
          return {
            folders: t.folders.filter((x) => !fresh.folders.has(x.id)),
            sessions: t.sessions
              .filter((x) => !removedIds.has(x.id))
              .map((x) =>
                x.connection.type === "ssh" && x.connection.jump && removedIds.has(x.connection.jump)
                  ? { ...x, connection: { ...x.connection, jump: undefined } }
                  : x,
              ),
          };
        }),
    });
  };

  const duplicate = (s: SavedSession) =>
    updateTree((t) => ({
      ...t,
      sessions: [...t.sessions, { ...s, id: new_id(), name: `${s.name} (copy)` }],
    }));

  const sessionItem = (s: SavedSession) => (
    <Menu key={s.id} positioning="below-end" openOnContext>
      <MenuTrigger disableButtonEnhancement>
        <TreeItem
          itemType="leaf"
          value={s.id}
          title={`${s.name} · ${describe(s, profileName)}\nDouble-click to open`}
          onDoubleClick={() => onOpen(s, "tab")}
          onKeyDown={(e) => e.key === "Enter" && onOpen(s, "tab")}
        >
          <TreeItemLayout
            iconBefore={s.connection.type === "ssh" ? <ServerRegular /> : <WindowConsoleRegular />}
          >
            <span className={styles.itemName}>{s.name}</span>
          </TreeItemLayout>
        </TreeItem>
      </MenuTrigger>
      <MenuPopover>
        <MenuList>
          <MenuItem icon={<TabAddRegular />} onClick={() => onOpen(s, "tab")}>
            Open in new tab
          </MenuItem>
          <MenuItem icon={<SplitVerticalRegular />} onClick={() => onOpen(s, "right")}>
            Open in split to the right
          </MenuItem>
          <MenuItem icon={<SplitHorizontalRegular />} onClick={() => onOpen(s, "down")}>
            Open in split below
          </MenuItem>
          <MenuDivider />
          <MenuItem icon={<EditRegular />} onClick={() => setSessionDialog(s)}>
            Edit…
          </MenuItem>
          <MenuItem icon={<OptionsRegular />} onClick={() => setOverrides({ kind: "session", id: s.id })}>
            Terminal settings…
          </MenuItem>
          <MenuItem icon={<CopyRegular />} onClick={() => duplicate(s)}>
            Duplicate
          </MenuItem>
          <MenuDivider />
          <MenuItem icon={<DeleteRegular />} onClick={() => deleteSession(s)}>
            Delete
          </MenuItem>
        </MenuList>
      </MenuPopover>
    </Menu>
  );

  const folderItem = (f: Folder, visited: Set<string> = new Set()): ReactElement | null => {
    if (visited.has(f.id)) return null;
    const nextVisited = new Set(visited);
    nextVisited.add(f.id);
    const childFolders = tree.folders.filter((x) => x.parent === f.id && !nextVisited.has(x.id)).sort(byName);
    const childSessions = tree.sessions.filter((x) => x.folder === f.id).sort(byName);
    const open = expanded.has(f.id);
    return (
      <Menu key={f.id} positioning="below-end" openOnContext>
        <MenuTrigger disableButtonEnhancement>
          <TreeItem itemType="branch" value={f.id}>
            <TreeItemLayout iconBefore={open ? <FolderOpenRegular /> : <FolderRegular />}>
              {f.name}
            </TreeItemLayout>
            <Tree>
              {childFolders.map((cf) => folderItem(cf, nextVisited))}
              {childSessions.map(sessionItem)}
            </Tree>
          </TreeItem>
        </MenuTrigger>
        <MenuPopover>
          <MenuList>
            <MenuItem icon={<AddRegular />} onClick={() => setSessionDialog({ folder: f.id })}>
              New session here…
            </MenuItem>
            <MenuItem icon={<FolderAddRegular />} onClick={() => setFolderDialog({ parent: f.id })}>
              New folder here…
            </MenuItem>
            <MenuDivider />
            <MenuItem icon={<EditRegular />} onClick={() => setFolderDialog(f)}>
              Rename or move…
            </MenuItem>
            <MenuItem icon={<OptionsRegular />} onClick={() => setOverrides({ kind: "folder", id: f.id })}>
              Terminal settings…
            </MenuItem>
            <MenuDivider />
            <MenuItem icon={<DeleteRegular />} onClick={() => deleteFolder(f)}>
              Delete
            </MenuItem>
          </MenuList>
        </MenuPopover>
      </Menu>
    );
  };

  const searchResults = useMemo(() => {
    const q = query.trim().toLowerCase();
    return q ? tree.sessions.filter((s) => s.name.toLowerCase().includes(q)).sort(byName) : null;
  }, [query, tree.sessions]);

  const topFolders = tree.folders
    .filter((f) => !f.parent || !tree.folders.some((x) => x.id === f.parent))
    .sort(byName);
  const topSessions = tree.sessions
    .filter((s) => !s.folder || !tree.folders.some((x) => x.id === s.folder))
    .sort(byName);
  const isEmpty = tree.folders.length === 0 && tree.sessions.length === 0;

  const startResize = (e: React.PointerEvent<HTMLDivElement>) => {
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const startX = e.clientX;
    const startW = width;
    const move = (ev: PointerEvent) =>
      onResize(Math.round(Math.min(600, Math.max(180, startW + ev.clientX - startX))));
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      el.removeEventListener("lostpointercapture", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
    el.addEventListener("lostpointercapture", up);
  };

  return (
    <nav className={styles.root} style={{ width }} aria-label="Saved sessions">
      <div className={styles.head}>
        <span className={styles.title}>Sessions</span>
        <Tooltip content="New session" relationship="label">
          <Button
            appearance="subtle"
            size="small"
            icon={<AddRegular />}
            onClick={() => setSessionDialog({})}
          />
        </Tooltip>
        <Tooltip content="New folder" relationship="label">
          <Button
            appearance="subtle"
            size="small"
            icon={<FolderAddRegular />}
            onClick={() => setFolderDialog({})}
          />
        </Tooltip>
      </div>
      <QuickConnect onConnect={onQuickConnect} />
      <SearchBox
        className={styles.search}
        size="small"
        placeholder="Filter sessions"
        value={query}
        onChange={(_, d) => setQuery(d.value)}
      />
      <div className={styles.tree}>
        {isEmpty && (
          <div className={styles.empty}>
            No saved sessions yet. Use <strong>+</strong> to save a shell with its own name, folder, starting
            directory and terminal settings.
          </div>
        )}
        {searchResults ? (
          searchResults.length ? (
            <Tree aria-label="Matching sessions" size="small">
              {searchResults.map(sessionItem)}
            </Tree>
          ) : (
            <div className={styles.empty}>No sessions match “{query}”.</div>
          )
        ) : (
          <Tree
            aria-label="Saved sessions"
            size="small"
            openItems={expanded}
            onOpenChange={(_, d) => setOpen(d.openItems)}
          >
            {topFolders.map((f) => folderItem(f))}
            {topSessions.map(sessionItem)}
          </Tree>
        )}
      </div>
      <div className={styles.grip} onPointerDown={startResize} role="separator" aria-orientation="vertical" />

      <SessionDialog initial={sessionDialog} onClose={() => setSessionDialog(null)} />
      <FolderDialog initial={folderDialog} onClose={() => setFolderDialog(null)} />
      <OverridesDialog target={overrides} onClose={() => setOverrides(null)} />
      <ConfirmDialog request={confirm} onClose={() => setConfirm(null)} />
    </nav>
  );
}
