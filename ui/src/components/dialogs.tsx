import { useEffect, useMemo, useState } from "react";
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
  Radio,
  RadioGroup,
  Select,
  SpinButton,
  Switch,
} from "@fluentui/react-components";
import { api } from "../api";
import { new_id } from "../config/ids";
import { layersAbove, resolveLayers } from "../config/resolve";
import { useSettings } from "../config/store";
import type { Folder, SavedSession, SessionTree } from "../config/types";
import { TerminalSettingsForm } from "./TerminalSettingsForm";

const useStyles = makeStyles({
  fields: { display: "flex", flexDirection: "column", gap: "12px" },
  row: { display: "grid", gridTemplateColumns: "minmax(0, 1fr) 110px", gap: "12px" },
  wide: { width: "min(860px, 92vw)", maxWidth: "none" },
  medium: { width: "min(560px, 92vw)", maxWidth: "none" },
  scroll: { maxHeight: "65vh", overflowY: "auto", paddingRight: "8px" },
  saved: { display: "flex", alignItems: "center", gap: "8px" },
});

/** Folders as indented options, optionally excluding one folder and its descendants. */
export function folderOptions(tree: SessionTree, exclude?: string): { id: string; label: string }[] {
  const out: { id: string; label: string }[] = [];
  const visited = new Set<string>();
  const walk = (parent: string | undefined, depth: number) => {
    tree.folders
      .filter((f) => f.parent === parent && f.id !== exclude && !visited.has(f.id))
      .sort((a, b) => a.name.localeCompare(b.name))
      .forEach((f) => {
        visited.add(f.id);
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
  const { tree, config, visibleProfiles, defaultProfile, updateTree } = useSettings();
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");
  const [kind, setKind] = useState<"local" | "ssh">("local");
  // Local
  const [profile, setProfile] = useState("");
  const [cwd, setCwd] = useState("");
  // SSH
  const [host, setHost] = useState("");
  const [port, setPort] = useState(22);
  const [user, setUser] = useState("");
  const [key, setKey] = useState("");
  const [agent, setAgent] = useState(true);
  const [jump, setJump] = useState("");
  const [keepalive, setKeepalive] = useState(30);
  const [term, setTerm] = useState("");
  const [password, setPassword] = useState("");
  const [passwordSaved, setPasswordSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [aiProvider, setAiProvider] = useState("");

  useEffect(() => {
    if (!initial) return;
    const c = initial.connection;
    setName(initial.name ?? "");
    setFolder(initial.folder ?? "");
    setKind(c?.type ?? "local");
    setProfile(c?.type === "local" ? c.profile : (defaultProfile?.id ?? ""));
    setCwd(c?.type === "local" ? (c.cwd ?? "") : "");
    setHost(c?.type === "ssh" ? c.host : "");
    setPort(c?.type === "ssh" ? c.port : 22);
    setUser(c?.type === "ssh" ? c.user : "");
    setKey(c?.type === "ssh" ? (c.key ?? "") : "");
    setAgent(c?.type === "ssh" ? c.agent : true);
    setJump(c?.type === "ssh" ? (c.jump ?? "") : "");
    setKeepalive(c?.type === "ssh" ? c.keepalive : 30);
    setTerm(c?.type === "ssh" ? (c.term ?? "") : "");
    setAiProvider(initial.ai_provider ?? "");
    setPassword("");
    setError(null);
    setPasswordSaved(false);
    if (initial.id) void api.passwordSaved(initial.id).then(setPasswordSaved, () => {});
  }, [initial, defaultProfile]);

  const editing = Boolean(initial?.id);
  const valid =
    name.trim() !== "" &&
    (kind === "local"
      ? profile !== ""
      : host.trim() !== "" && user.trim() !== "" && port > 0 && port < 65536);
  // Other SSH sessions can be jump hosts, excluding any that would form a jump cycle.
  const wouldCycle = (candidateId: string): boolean => {
    if (!initial?.id) return false;
    const seen = new Set<string>([initial.id]);
    let cur: string | undefined = candidateId;
    while (cur) {
      if (seen.has(cur)) return true;
      seen.add(cur);
      const s = tree.sessions.find((x) => x.id === cur);
      cur = s && s.connection.type === "ssh" ? s.connection.jump : undefined;
    }
    return false;
  };
  const jumpHosts = tree.sessions.filter(
    (s) => s.connection.type === "ssh" && s.id !== initial?.id && !wouldCycle(s.id),
  );

  const save = async () => {
    const id = initial?.id ?? new_id();
    const session: SavedSession = {
      id,
      name: name.trim(),
      folder: folder || undefined,
      connection:
        kind === "local"
          ? { type: "local", profile, cwd: cwd.trim() || undefined }
          : {
              type: "ssh",
              host: host.trim(),
              port,
              user: user.trim(),
              key: key || undefined,
              agent,
              jump: jump || undefined,
              keepalive,
              term: term.trim() || undefined,
            },
      terminal: initial?.terminal ?? {},
      ai_provider: aiProvider || undefined,
    };
    if (kind === "ssh" && password) {
      try {
        await api.savePassword(id, password);
      } catch (e) {
        setError(`The password could not be saved: ${e}`);
        return;
      }
    }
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
      <DialogSurface className={styles.medium}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (valid) void save();
          }}
        >
          <DialogBody>
            <DialogTitle>{editing ? "Edit session" : "New session"}</DialogTitle>
            <DialogContent className={`${styles.fields} ${styles.scroll}`}>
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
              <Field label="Connection">
                <RadioGroup
                  layout="horizontal"
                  value={kind}
                  onChange={(_, d) => setKind(d.value as "local" | "ssh")}
                >
                  <Radio value="local" label="Local shell" />
                  <Radio value="ssh" label="SSH" />
                </RadioGroup>
              </Field>

              {kind === "local" && (
                <>
                  <Field label="Shell" required>
                    <Select value={profile} onChange={(_, d) => setProfile(d.value)}>
                      {visibleProfiles.map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.name}
                        </option>
                      ))}
                    </Select>
                  </Field>
                  <Field label="Starting directory" hint="Leave empty to use your home folder.">
                    <Input
                      value={cwd}
                      onChange={(_, d) => setCwd(d.value)}
                      placeholder="C:\path\to\project"
                    />
                  </Field>
                </>
              )}

              {kind === "ssh" && (
                <>
                  <div className={styles.row}>
                    <Field label="Host" required>
                      <Input
                        value={host}
                        onChange={(_, d) => setHost(d.value)}
                        placeholder="server.example.com"
                      />
                    </Field>
                    <Field label="Port">
                      <SpinButton
                        value={port}
                        min={1}
                        max={65535}
                        onChange={(_, d) => {
                          const raw =
                            typeof d.value === "number"
                              ? d.value
                              : d.displayValue?.trim()
                                ? Number(d.displayValue)
                                : NaN;
                          if (Number.isInteger(raw) && raw >= 1 && raw <= 65535) setPort(raw);
                        }}
                      />
                    </Field>
                  </div>
                  <Field label="Username" required>
                    <Input value={user} onChange={(_, d) => setUser(d.value)} />
                  </Field>
                  <Field
                    label="SSH key"
                    hint={
                      config.keys.length === 0
                        ? "Add or generate keys in Settings › SSH keys."
                        : "Tried first, before agent keys and passwords."
                    }
                  >
                    <Select value={key} onChange={(_, d) => setKey(d.value)}>
                      <option value="">(none)</option>
                      {config.keys.map((k) => (
                        <option key={k.id} value={k.id}>
                          {k.name} ({k.algorithm})
                        </option>
                      ))}
                    </Select>
                  </Field>
                  <Switch
                    label="Also try keys from the SSH agent or Pageant"
                    checked={agent}
                    onChange={(_, d) => setAgent(d.checked)}
                  />
                  <Field
                    label="Password"
                    hint="Optional. Saved in your system credential store, never in HikariTerm's files. Leave empty to be asked when connecting."
                  >
                    {passwordSaved && !password ? (
                      <div className={styles.saved}>
                        <Caption1>A password is saved for this session.</Caption1>
                        <Button
                          size="small"
                          onClick={() => {
                            if (initial?.id) void api.forgetPassword(initial.id);
                            setPasswordSaved(false);
                          }}
                        >
                          Forget it
                        </Button>
                      </div>
                    ) : (
                      <Input type="password" value={password} onChange={(_, d) => setPassword(d.value)} />
                    )}
                  </Field>
                  <Field label="Jump host" hint="Connect through another saved SSH session (like ProxyJump).">
                    <Select value={jump} onChange={(_, d) => setJump(d.value)}>
                      <option value="">(none, connect directly)</option>
                      {jumpHosts.map((s) => (
                        <option key={s.id} value={s.id}>
                          {s.name}
                        </option>
                      ))}
                    </Select>
                  </Field>
                  <div className={styles.row}>
                    <Field label="Terminal type (TERM)" hint="Leave empty for xterm-256color.">
                      <Input
                        value={term}
                        onChange={(_, d) => setTerm(d.value)}
                        placeholder="xterm-256color"
                      />
                    </Field>
                    <Field label="Keepalive (s)" hint="0 = off">
                      <SpinButton
                        value={keepalive}
                        min={0}
                        max={3600}
                        step={5}
                        onChange={(_, d) => {
                          const raw =
                            typeof d.value === "number"
                              ? d.value
                              : d.displayValue?.trim()
                                ? Number(d.displayValue)
                                : NaN;
                          if (Number.isInteger(raw) && raw >= 0 && raw <= 3600) setKeepalive(raw);
                        }}
                      />
                    </Field>
                  </div>
                </>
              )}
              {config.ai.providers.length > 0 && (
                <Field label="AI provider" hint="Used by the assistant for questions about this session.">
                  <Select value={aiProvider} onChange={(_, d) => setAiProvider(d.value)}>
                    <option value="">(default)</option>
                    {config.ai.providers.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name}
                      </option>
                    ))}
                  </Select>
                </Field>
              )}
              {error && <Caption1 style={{ color: "var(--colorPaletteRedForeground1)" }}>{error}</Caption1>}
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
