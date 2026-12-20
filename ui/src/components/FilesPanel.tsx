import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Button,
  Caption1,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Field,
  Input,
  makeStyles,
  Menu,
  MenuItem,
  MenuList,
  MenuPopover,
  MenuTrigger,
  Spinner,
  Text,
  tokens,
  Toolbar,
  ToolbarButton,
  Tooltip,
} from "@fluentui/react-components";
import {
  ArrowDownloadRegular,
  ArrowUpRegular,
  ArrowSyncRegular,
  ArrowUploadRegular,
  DeleteRegular,
  DismissRegular,
  DocumentRegular,
  FolderAddRegular,
  FolderRegular,
  HomeRegular,
  LinkRegular,
  RenameRegular,
  WindowConsoleRegular,
} from "@fluentui/react-icons";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { api, type RemoteEntry } from "../api";
import { formatBytes, isFinished, useTransfers } from "../transfers";
import type { PaneState } from "../workspace";
import { ConfirmDialog, type ConfirmRequest } from "./dialogs";

const useStyles = makeStyles({
  root: {
    position: "relative",
    display: "flex",
    flexDirection: "column",
    flexShrink: 0,
    minWidth: 0,
    borderLeft: `1px solid ${tokens.colorNeutralStroke2}`,
    backgroundColor: tokens.colorNeutralBackground2,
  },
  head: { display: "flex", alignItems: "center", gap: "4px", padding: "6px 6px 0 10px" },
  title: {
    fontWeight: tokens.fontWeightSemibold,
    flexGrow: 1,
    overflow: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
  },
  toolbar: { flexWrap: "wrap", padding: "2px 4px" },
  path: { margin: "0 8px 6px" },
  list: { overflowY: "auto", flexGrow: 1, outline: "none" },
  row: {
    display: "grid",
    gridTemplateColumns: "20px minmax(0, 1fr) auto",
    alignItems: "center",
    columnGap: "8px",
    padding: "3px 10px",
    cursor: "default",
    userSelect: "none",
    ":hover": { backgroundColor: tokens.colorSubtleBackgroundHover },
  },
  selected: {
    backgroundColor: tokens.colorSubtleBackgroundSelected,
    ":hover": { backgroundColor: tokens.colorSubtleBackgroundSelected },
  },
  name: { overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" },
  meta: { color: tokens.colorNeutralForeground3, textAlign: "right", whiteSpace: "nowrap" },
  message: { padding: "12px", color: tokens.colorNeutralForeground3 },
  error: { padding: "12px", color: tokens.colorPaletteRedForeground1 },
  footer: {
    padding: "4px 10px",
    borderTop: `1px solid ${tokens.colorNeutralStroke3}`,
    color: tokens.colorNeutralForeground3,
  },
  grip: {
    position: "absolute",
    top: 0,
    bottom: 0,
    left: "-3px",
    width: "6px",
    cursor: "col-resize",
    zIndex: 5,
    ":hover": { backgroundColor: tokens.colorBrandStroke1 },
  },
  dropping: { outline: `2px dashed ${tokens.colorBrandStroke1}`, outlineOffset: "-4px" },
});

/** Last folder shown per session, so reopening the panel returns there. */
const lastPath = new Map<number, string>();

const joinRemote = (dir: string, name: string) => (dir.endsWith("/") ? `${dir}${name}` : `${dir}/${name}`);
const parentRemote = (p: string) => {
  const t = p.replace(/\/+$/, "");
  const i = t.lastIndexOf("/");
  return i <= 0 ? "/" : t.slice(0, i);
};

function formatDate(secs: number | null): string {
  if (!secs) return "";
  const d = new Date(secs * 1000);
  const sameYear = d.getFullYear() === new Date().getFullYear();
  return d.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    ...(sameYear ? { hour: "2-digit", minute: "2-digit" } : { year: "numeric" }),
  });
}

interface FilesPanelProps {
  pane: PaneState | undefined;
  width: number;
  /** True while files are dragged over the panel. */
  dropping: boolean;
  onResize: (width: number) => void;
  onClose: () => void;
  /** The folder shown, so drops elsewhere can use it. */
  onPathChange: (sessionId: number, path: string) => void;
}

export function FilesPanel({ pane, width, dropping, onResize, onClose, onPathChange }: FilesPanelProps) {
  const styles = useStyles();
  const { upload, download, transfers } = useTransfers();
  const sessionId = pane?.launch.kind === "ssh" && !pane.exited ? pane.session?.id : undefined;
  const [path, setPath] = useState<string | null>(null);
  const [pathText, setPathText] = useState("");
  const [entries, setEntries] = useState<RemoteEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [confirm, setConfirm] = useState<ConfirmRequest | null>(null);
  const [nameDialog, setNameDialog] = useState<{
    title: string;
    initial: string;
    onOk: (v: string) => void;
  } | null>(null);
  const loadSeq = useRef(0);

  // The parent's callback changes on every render; keep it out of effect
  // dependencies so a re-render cannot reset the panel.
  const onPathChangeRef = useRef(onPathChange);
  onPathChangeRef.current = onPathChange;

  const go = useCallback(
    (p: string) => {
      if (sessionId === undefined) return;
      lastPath.set(sessionId, p);
      onPathChangeRef.current(sessionId, p);
      setPath(p);
      setPathText(p);
      setSelected(new Set());
    },
    [sessionId],
  );

  // Pick the starting folder for this session.
  useEffect(() => {
    let live = true;
    setEntries(null);
    setError(null);
    if (sessionId === undefined) {
      setPath(null);
      return;
    }
    const remembered = lastPath.get(sessionId);
    if (remembered) go(remembered);
    else
      api.sftpHome(sessionId).then(
        (p) => live && go(p),
        (e) => {
          if (live) setError(String(e));
        },
      );
    return () => {
      live = false;
    };
  }, [sessionId, go]);

  const load = useCallback(() => {
    if (sessionId === undefined || path === null) return;
    const seq = ++loadSeq.current;
    setError(null);
    api.sftpList(sessionId, path).then(
      (list) => seq === loadSeq.current && setEntries(list),
      (e) => {
        if (seq !== loadSeq.current) return;
        setEntries(null);
        setError(String(e));
      },
    );
  }, [sessionId, path]);
  useEffect(load, [load]);

  // Refresh when an upload into this folder finishes.
  const finishedHere = useMemo(
    () =>
      transfers.filter(
        (t) =>
          t.sessionId === sessionId && t.direction === "upload" && t.destination === path && isFinished(t),
      ).length,
    [transfers, sessionId, path],
  );
  useEffect(() => {
    if (finishedHere) load();
  }, [finishedHere, load]);

  const selectedEntries = (entries ?? []).filter((e) => selected.has(e.path));

  const onRowClick = (e: React.MouseEvent, entry: RemoteEntry) => {
    setSelected((s) => {
      if (e.ctrlKey || e.metaKey) {
        const n = new Set(s);
        if (n.has(entry.path)) n.delete(entry.path);
        else n.add(entry.path);
        return n;
      }
      return new Set([entry.path]);
    });
  };

  const downloadSelected = async (items: RemoteEntry[]) => {
    if (sessionId === undefined || items.length === 0) return;
    const fallback = (await api.downloadsDir()) ?? undefined;
    const dir = await openFileDialog({ directory: true, defaultPath: fallback, title: "Download to folder" });
    if (typeof dir === "string")
      await download(
        sessionId,
        items.map((i) => i.path),
        dir,
      );
  };

  const uploadPicked = async (directory: boolean) => {
    if (sessionId === undefined || path === null) return;
    const picked = await openFileDialog({
      multiple: !directory,
      directory,
      title: directory ? "Upload folder" : "Upload files",
    });
    const paths = picked === null ? [] : Array.isArray(picked) ? picked : [picked];
    if (paths.length) await upload(sessionId, paths, path);
  };

  const runOp = async (op: () => Promise<void>) => {
    try {
      await op();
      load();
    } catch (e) {
      setError(String(e));
    }
  };

  const remove = () => {
    if (sessionId === undefined || selectedEntries.length === 0) return;
    const dirs = selectedEntries.filter((e) => e.kind === "dir").length;
    const names = selectedEntries.map((e) => e.name);
    setConfirm({
      title:
        selectedEntries.length === 1 ? `Delete “${names[0]}”?` : `Delete ${selectedEntries.length} items?`,
      message:
        `This permanently deletes ${selectedEntries.length === 1 ? "it" : "them"} on the server` +
        (dirs ? ", including everything inside the selected folders" : "") +
        ". There is no recycle bin.",
      confirmLabel: "Delete",
      onConfirm: () =>
        void runOp(async () => {
          for (const e of selectedEntries) await api.sftpDelete(sessionId, e.path);
        }),
    });
  };

  const startResize = (e: React.PointerEvent<HTMLDivElement>) => {
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const startX = e.clientX;
    const startW = width;
    const move = (ev: PointerEvent) =>
      onResize(Math.round(Math.min(800, Math.max(240, startW - (ev.clientX - startX)))));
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

  const connected = sessionId !== undefined;
  const target = pane?.launch.kind === "ssh" ? pane.launch.target : undefined;

  return (
    <aside
      className={`${styles.root} ${dropping ? styles.dropping : ""}`}
      style={{ width }}
      data-drop="files"
      aria-label="Remote files"
    >
      <div className={styles.grip} onPointerDown={startResize} role="separator" aria-orientation="vertical" />
      <div className={styles.head}>
        <span className={styles.title}>{target ? `Files · ${target.user}@${target.host}` : "Files"}</span>
        <Button
          size="small"
          appearance="subtle"
          icon={<DismissRegular />}
          aria-label="Close files"
          onClick={onClose}
        />
      </div>

      {!connected ? (
        <Text className={styles.message}>
          {pane?.launch.kind === "ssh"
            ? "Connect this SSH session to browse its files."
            : "Select an SSH session to browse and transfer its files."}
        </Text>
      ) : (
        <>
          <Toolbar size="small" className={styles.toolbar} aria-label="File actions">
            <Tooltip content="Up one folder" relationship="label">
              <ToolbarButton
                icon={<ArrowUpRegular />}
                disabled={path === "/"}
                onClick={() => path && go(parentRemote(path))}
              />
            </Tooltip>
            <Tooltip content="Home folder" relationship="label">
              <ToolbarButton
                icon={<HomeRegular />}
                onClick={() => void api.sftpHome(sessionId).then(go, (e) => setError(String(e)))}
              />
            </Tooltip>
            {pane?.cwd && (
              <Tooltip content={`Terminal's folder (${pane.cwd})`} relationship="label">
                <ToolbarButton icon={<WindowConsoleRegular />} onClick={() => go(pane.cwd!)} />
              </Tooltip>
            )}
            <Tooltip content="Refresh" relationship="label">
              <ToolbarButton icon={<ArrowSyncRegular />} onClick={load} />
            </Tooltip>
            <Tooltip content="New folder" relationship="label">
              <ToolbarButton
                icon={<FolderAddRegular />}
                disabled={path === null}
                onClick={() => {
                  if (path === null) return;
                  const dir = path;
                  setNameDialog({
                    title: "New folder",
                    initial: "",
                    onOk: (name) => void runOp(() => api.sftpMkdir(sessionId, joinRemote(dir, name))),
                  });
                }}
              />
            </Tooltip>
            <Menu>
              <MenuTrigger disableButtonEnhancement>
                <Tooltip content="Upload" relationship="label">
                  <ToolbarButton icon={<ArrowUploadRegular />} />
                </Tooltip>
              </MenuTrigger>
              <MenuPopover>
                <MenuList>
                  <MenuItem onClick={() => void uploadPicked(false)}>Upload files…</MenuItem>
                  <MenuItem onClick={() => void uploadPicked(true)}>Upload a folder…</MenuItem>
                </MenuList>
              </MenuPopover>
            </Menu>
            <Tooltip content="Download selected" relationship="label">
              <ToolbarButton
                icon={<ArrowDownloadRegular />}
                disabled={selectedEntries.length === 0}
                onClick={() => void downloadSelected(selectedEntries)}
              />
            </Tooltip>
            <Tooltip content="Rename" relationship="label">
              <ToolbarButton
                icon={<RenameRegular />}
                disabled={selectedEntries.length !== 1}
                onClick={() => {
                  const e = selectedEntries[0];
                  setNameDialog({
                    title: `Rename “${e.name}”`,
                    initial: e.name,
                    onOk: (name) =>
                      void runOp(() =>
                        api.sftpRename(sessionId, e.path, joinRemote(parentRemote(e.path), name)),
                      ),
                  });
                }}
              />
            </Tooltip>
            <Tooltip content="Delete" relationship="label">
              <ToolbarButton
                icon={<DeleteRegular />}
                disabled={selectedEntries.length === 0}
                onClick={remove}
              />
            </Tooltip>
          </Toolbar>
          <Input
            size="small"
            className={styles.path}
            value={pathText}
            aria-label="Remote folder"
            onChange={(_, d) => setPathText(d.value)}
            onKeyDown={(e) => e.key === "Enter" && pathText.trim() && go(pathText.trim())}
          />
          <div
            className={styles.list}
            tabIndex={0}
            onKeyDown={(e) => {
              if (e.key === "Delete") remove();
              if (e.key === "Backspace" && path) go(parentRemote(path));
            }}
          >
            {error && <div className={styles.error}>{error}</div>}
            {!error && entries === null && (
              <div className={styles.message}>
                <Spinner size="tiny" label="Loading…" />
              </div>
            )}
            {entries?.length === 0 && (
              <div className={styles.message}>This folder is empty. Drop files here to upload them.</div>
            )}
            {entries?.map((e) => (
              <div
                key={e.path}
                className={`${styles.row} ${selected.has(e.path) ? styles.selected : ""}`}
                role="row"
                aria-selected={selected.has(e.path)}
                title={[e.name, e.permissions, e.kind === "file" ? formatBytes(e.size) : ""]
                  .filter(Boolean)
                  .join(" · ")}
                onClick={(ev) => onRowClick(ev, e)}
                onDoubleClick={() => {
                  if (e.kind === "dir") go(e.path);
                  else if (e.kind === "symlink") {
                    // Try navigating into the symlink target; if it's a file, fall back to downloading it.
                    void api.sftpList(sessionId, e.path).then(
                      () => go(e.path),
                      () => void downloadSelected([e]),
                    );
                  } else {
                    void downloadSelected([e]);
                  }
                }}
              >
                {e.kind === "dir" ? (
                  <FolderRegular />
                ) : e.kind === "symlink" ? (
                  <LinkRegular />
                ) : (
                  <DocumentRegular />
                )}
                <span className={styles.name}>{e.name}</span>
                <Caption1 className={styles.meta}>
                  {e.kind === "dir"
                    ? formatDate(e.modified)
                    : `${formatBytes(e.size)} · ${formatDate(e.modified)}`}
                </Caption1>
              </div>
            ))}
          </div>
          <Caption1 className={styles.footer}>
            {entries ? `${entries.length} item${entries.length === 1 ? "" : "s"}` : ""}
            {selectedEntries.length ? ` · ${selectedEntries.length} selected` : ""} · Drop files here to
            upload
          </Caption1>
        </>
      )}

      <ConfirmDialog request={confirm} onClose={() => setConfirm(null)} />
      {nameDialog && <NameDialog {...nameDialog} onClose={() => setNameDialog(null)} />}
    </aside>
  );
}

function NameDialog({
  title,
  initial,
  onOk,
  onClose,
}: {
  title: string;
  initial: string;
  onOk: (v: string) => void;
  onClose: () => void;
}) {
  const [value, setValue] = useState(initial);
  const trimmed = value.trim();
  const invalidReason =
    trimmed === "." || trimmed === ".."
      ? 'Name cannot be "." or ".."'
      : /[\\/\0]/.test(value)
        ? "Names cannot contain / or \\"
        : undefined;
  const valid = trimmed !== "" && !invalidReason;
  return (
    <Dialog open onOpenChange={(_, d) => !d.open && onClose()}>
      <DialogSurface style={{ maxWidth: 420 }}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (!valid) return;
            onOk(trimmed);
            onClose();
          }}
        >
          <DialogBody>
            <DialogTitle>{title}</DialogTitle>
            <DialogContent>
              <Field label="Name" validationMessage={invalidReason}>
                <Input value={value} onChange={(_, d) => setValue(d.value)} autoFocus />
              </Field>
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={onClose}>
                Cancel
              </Button>
              <Button appearance="primary" type="submit" disabled={!valid}>
                OK
              </Button>
            </DialogActions>
          </DialogBody>
        </form>
      </DialogSurface>
    </Dialog>
  );
}
