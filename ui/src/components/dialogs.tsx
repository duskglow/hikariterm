import { useEffect, useMemo, useState } from "react";
import {
  Button,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Field,
  Input,
  makeStyles,
  Select,
} from "@fluentui/react-components";
import { new_id } from "../config/ids";
import { layersAbove, resolveLayers } from "../config/resolve";
import { useSettings } from "../config/store";
import type { Folder, SavedSession, SessionTree } from "../config/types";
import { TerminalSettingsForm } from "./TerminalSettingsForm";

const useStyles = makeStyles({
  fields: { display: "flex", flexDirection: "column", gap: "12px" },
  wide: { width: "min(860px, 92vw)", maxWidth: "none" },
  scroll: { maxHeight: "65vh", overflowY: "auto", paddingRight: "8px" },
});

/** Folders as indented options, optionally excluding one folder and its descendants. */
export function folderOptions(tree: SessionTree, exclude?: string): { id: string; label: string }[] {
  const out: { id: string; label: string }[] = [];
  const walk = (parent: string | undefined, depth: number) => {
    tree.folders
      .filter((f) => f.parent === parent && f.id !== exclude)
      .sort((a, b) => a.name.localeCompare(b.name))
      .forEach((f) => {
        out.push({ id: f.id, label: `${"\u2003".repeat(depth)}${f.name}` });
        walk(f.id, depth + 1);
      });
  };
  walk(undefined, 0);
  return out;
}

// ------------------------------------------------------------------ session

interface SessionDialogProps {
  /** Existing session to edit, or a partial for a new one. */
  initial: Partial<SavedSession> | null;
  onClose: () => void;
}

export function SessionDialog({ initial, onClose }: SessionDialogProps) {
  const styles = useStyles();
  const { tree, visibleProfiles, defaultProfile, updateTree } = useSettings();
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");
  const [profile, setProfile] = useState("");
  const [cwd, setCwd] = useState("");

  useEffect(() => {
    if (!initial) return;
    const conn = initial.connection;
    setName(initial.name ?? "");
    setFolder(initial.folder ?? "");
    setProfile(conn?.profile ?? defaultProfile?.id ?? "");
    setCwd(conn?.cwd ?? "");
  }, [initial, defaultProfile]);

  const editing = Boolean(initial?.id);
  const valid = name.trim() !== "" && profile !== "";

  const save = () => {
    const session: SavedSession = {
      id: initial?.id ?? new_id(),
      name: name.trim(),
      folder: folder || undefined,
      connection: { type: "local", profile, cwd: cwd.trim() || undefined },
      terminal: initial?.terminal ?? {},
    };
    updateTree((t) => ({
      ...t,
      sessions: editing
        ? t.sessions.map((s) => (s.id === session.id ? session : s))
        : [...t.sessions, session],
    }));
    onClose();
  };

  return (
    <Dialog open={initial !== null} onOpenChange={(_, d) => !d.open && onClose()}>
      <DialogSurface>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (valid) save();
          }}
        >
          <DialogBody>
            <DialogTitle>{editing ? "Edit session" : "New session"}</DialogTitle>
            <DialogContent className={styles.fields}>
              <Field label="Name" required>
                <Input value={name} onChange={(_, d) => setName(d.value)} autoFocus />
              </Field>
              <Field label="Folder">
                <Select value={folder} onChange={(_, d) => setFolder(d.value)}>
                  <option value="">(top level)</option>
                  {folderOptions(tree).map((f) => (
                    <option key={f.id} value={f.id}>
                      {f.label}
                    </option>
                  ))}
                </Select>
              </Field>
              <Field label="Shell" required hint="SSH and serial connections come in later versions.">
                <Select value={profile} onChange={(_, d) => setProfile(d.value)}>
                  {visibleProfiles.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </Select>
              </Field>
              <Field label="Starting directory" hint="Leave empty to use your home folder.">
                <Input value={cwd} onChange={(_, d) => setCwd(d.value)} placeholder="C:\path\to\project" />
              </Field>
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={onClose}>
                Cancel
              </Button>
              <Button appearance="primary" type="submit" disabled={!valid}>
                {editing ? "Save" : "Create"}
              </Button>
            </DialogActions>
          </DialogBody>
        </form>
      </DialogSurface>
    </Dialog>
  );
}

// ------------------------------------------------------------------- folder

interface FolderDialogProps {
  initial: Partial<Folder> | null;
  onClose: () => void;
}

export function FolderDialog({ initial, onClose }: FolderDialogProps) {
  const styles = useStyles();
  const { tree, updateTree } = useSettings();
  const [name, setName] = useState("");
  const [parent, setParent] = useState("");

  useEffect(() => {
    if (!initial) return;
    setName(initial.name ?? "");
    setParent(initial.parent ?? "");
  }, [initial]);

  const editing = Boolean(initial?.id);
  const options = useMemo(() => folderOptions(tree, initial?.id), [tree, initial]);

  const save = () => {
    const folder: Folder = {
      id: initial?.id ?? new_id(),
      name: name.trim(),
      parent: parent || undefined,
      terminal: initial?.terminal ?? {},
    };
    updateTree((t) => ({
      ...t,
      folders: editing ? t.folders.map((f) => (f.id === folder.id ? folder : f)) : [...t.folders, folder],
    }));
    onClose();
  };

  return (
    <Dialog open={initial !== null} onOpenChange={(_, d) => !d.open && onClose()}>
      <DialogSurface>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim()) save();
          }}
        >
          <DialogBody>
            <DialogTitle>{editing ? "Edit folder" : "New folder"}</DialogTitle>
            <DialogContent className={styles.fields}>
              <Field label="Name" required>
                <Input value={name} onChange={(_, d) => setName(d.value)} autoFocus />
              </Field>
              <Field label="Inside">
                <Select value={parent} onChange={(_, d) => setParent(d.value)}>
                  <option value="">(top level)</option>
                  {options.map((f) => (
                    <option key={f.id} value={f.id}>
                      {f.label}
                    </option>
                  ))}
                </Select>
              </Field>
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={onClose}>
                Cancel
              </Button>
              <Button appearance="primary" type="submit" disabled={!name.trim()}>
                {editing ? "Save" : "Create"}
              </Button>
            </DialogActions>
          </DialogBody>
        </form>
      </DialogSurface>
    </Dialog>
  );
}

// ------------------------------------------------------- terminal overrides

export type OverrideTarget = { kind: "folder" | "session"; id: string } | null;

/** Edits a folder's or saved session's terminal overrides. Changes apply live. */
export function OverridesDialog({ target, onClose }: { target: OverrideTarget; onClose: () => void }) {
  const styles = useStyles();
  const { config, tree, updateTree } = useSettings();

  const item =
    target?.kind === "folder"
      ? tree.folders.find((f) => f.id === target.id)
      : target
        ? tree.sessions.find((s) => s.id === target.id)
        : undefined;

  // Layers below this item: global, then parent folders.
  const parentFolder =
    target?.kind === "folder" ? (item as Folder | undefined)?.parent : (item as SavedSession)?.folder;
  const inherited = useMemo(
    () => resolveLayers(layersAbove(config.terminal, tree, parentFolder)),
    [config.terminal, tree, parentFolder],
  );

  if (!target || !item) return null;

  const onChange = (terminal: SavedSession["terminal"]) =>
    updateTree((t) =>
      target.kind === "folder"
        ? { ...t, folders: t.folders.map((f) => (f.id === target.id ? { ...f, terminal } : f)) }
        : { ...t, sessions: t.sessions.map((s) => (s.id === target.id ? { ...s, terminal } : s)) },
    );

  return (
    <Dialog open onOpenChange={(_, d) => !d.open && onClose()}>
      <DialogSurface className={styles.wide}>
        <DialogBody>
          <DialogTitle>
            Terminal settings: {target.kind === "folder" ? "folder" : "session"} “{item.name}”
          </DialogTitle>
          <DialogContent className={styles.scroll}>
            <p style={{ marginTop: 0 }}>
              Changes here apply only to{" "}
              {target.kind === "folder" ? "sessions in this folder" : "this session"} and take effect
              immediately. Anything you don't change is inherited.
            </p>
            <TerminalSettingsForm value={item.terminal} inherited={inherited} onChange={onChange} />
          </DialogContent>
          <DialogActions>
            <Button appearance="primary" onClick={onClose}>
              Done
            </Button>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  );
}

// ------------------------------------------------------------------ confirm

export interface ConfirmRequest {
  title: string;
  message: string;
  confirmLabel: string;
  onConfirm: () => void;
}

export function ConfirmDialog({ request, onClose }: { request: ConfirmRequest | null; onClose: () => void }) {
  return (
    <Dialog open={request !== null} onOpenChange={(_, d) => !d.open && onClose()}>
      <DialogSurface>
        <DialogBody>
          <DialogTitle>{request?.title}</DialogTitle>
          <DialogContent>{request?.message}</DialogContent>
          <DialogActions>
            <Button appearance="secondary" onClick={onClose}>
              Cancel
            </Button>
            <Button
              appearance="primary"
              onClick={() => {
                request?.onConfirm();
                onClose();
              }}
            >
              {request?.confirmLabel}
            </Button>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  );
}
