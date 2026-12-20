import { useCallback, useEffect, useState } from "react";
import {
  Badge,
  Button,
  Caption1,
  Card,
  Checkbox,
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
  MessageBar,
  MessageBarBody,
  Radio,
  RadioGroup,
  Select,
  Spinner,
  Text,
  Title3,
  tokens,
} from "@fluentui/react-components";
import {
  AddRegular,
  ArrowImportRegular,
  CopyRegular,
  DeleteRegular,
  FolderOpenRegular,
  KeyRegular,
  ServerRegular,
} from "@fluentui/react-icons";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { api, NEEDS_PASSPHRASE, type KeyType, type KnownHost } from "../api";
import { isSsh, targetFor } from "../config/ssh";
import { useSettings } from "../config/store";
import type { SshKey } from "../config/types";
import { ConfirmDialog, type ConfirmRequest } from "./dialogs";
import { TextInput } from "./TerminalSettingsForm";

const useStyles = makeStyles({
  heading: { display: "block", marginBottom: "4px" },
  lead: { display: "block", color: tokens.colorNeutralForeground3, marginBottom: "16px", maxWidth: "760px" },
  toolbar: { display: "flex", gap: "8px", marginBottom: "16px", flexWrap: "wrap" },
  list: { display: "flex", flexDirection: "column", gap: "8px", maxWidth: "860px" },
  card: { padding: "12px 14px", display: "flex", flexDirection: "column", gap: "6px" },
  head: { display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" },
  name: { flexGrow: 1, minWidth: "200px", maxWidth: "360px" },
  mono: {
    fontFamily: '"Cascadia Mono", Consolas, monospace',
    fontSize: "12px",
    color: tokens.colorNeutralForeground3,
    wordBreak: "break-all",
  },
  actions: { display: "flex", gap: "4px", flexWrap: "wrap" },
  fields: { display: "flex", flexDirection: "column", gap: "12px" },
  pathRow: { display: "flex", gap: "8px" },
  table: {
    borderCollapse: "collapse",
    maxWidth: "980px",
    width: "100%",
    "& th": { textAlign: "left", fontWeight: tokens.fontWeightSemibold, padding: "6px 12px 6px 0" },
    "& td": {
      padding: "6px 12px 6px 0",
      borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
      verticalAlign: "top",
    },
  },
  empty: { color: tokens.colorNeutralForeground3 },
});

// ----------------------------------------------------------------- SSH keys

export function KeysSection() {
  const styles = useStyles();
  const { config, tree, updateConfig, updateTree } = useSettings();
  const [generating, setGenerating] = useState(false);
  const [importing, setImporting] = useState(false);
  const [confirm, setConfirm] = useState<ConfirmRequest | null>(null);
  const [notice, setNotice] = useState<{ intent: "success" | "error"; text: string } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [savedPassphrases, setSavedPassphrases] = useState<Set<string>>(new Set());

  const refreshSaved = useCallback(() => {
    void Promise.all(
      config.keys.map(async (k) => [k.id, await api.keyPassphraseSaved(k.id).catch(() => false)] as const),
    ).then((pairs) => setSavedPassphrases(new Set(pairs.filter(([, s]) => s).map(([id]) => id))));
  }, [config.keys]);
  useEffect(refreshSaved, [refreshSaved]);

  const addKey = (key: SshKey) => {
    updateConfig((c) => ({ ...c, keys: [...c.keys, key] }));
    setNotice({ intent: "success", text: `Added “${key.name}” (${key.fingerprint}).` });
  };

  const rename = (id: string, name: string) =>
    updateConfig((c) => ({ ...c, keys: c.keys.map((k) => (k.id === id ? { ...k, name } : k)) }));

  const remove = (key: SshKey) => {
    const users = tree.sessions.filter((s) => s.connection.type === "ssh" && s.connection.key === key.id);
    setConfirm({
      title: `Delete key “${key.name}”?`,
      message: [
        key.managed
          ? "The key file in HikariTerm's key folder will be deleted. This cannot be undone; servers that only accept this key will refuse you."
          : `The key is removed from HikariTerm. The file itself (${key.path}) is not touched.`,
        users.length
          ? `${users.length} saved session(s) using it will fall back to the agent and passwords.`
          : "",
      ]
        .filter(Boolean)
        .join(" "),
      confirmLabel: "Delete",
      onConfirm: () => {
        void api
          .deleteKey(key.id)
          .then(() => {
            updateConfig((c) => ({ ...c, keys: c.keys.filter((k) => k.id !== key.id) }));
            updateTree((t) => ({
              ...t,
              sessions: t.sessions.map((s) =>
                s.connection.type === "ssh" && s.connection.key === key.id
                  ? { ...s, connection: { ...s.connection, key: undefined } }
                  : s,
              ),
            }));
          })
          .catch((e) => setNotice({ intent: "error", text: `Could not delete key: ${e}` }));
      },
    });
  };

  const install = async (key: SshKey, sessionId: string) => {
    const s = tree.sessions.find((x) => x.id === sessionId);
    if (!s || !isSsh(s)) return;
    setBusy(key.id);
    setNotice(null);
    try {
      const msg = await api.installPublicKey(targetFor(s, tree), key.id);
      setNotice({ intent: "success", text: msg });
    } catch (e) {
      setNotice({ intent: "error", text: `Could not install the key on ${s.name}: ${e}` });
    } finally {
      setBusy(null);
    }
  };

  const sshSessions = tree.sessions.filter(isSsh).sort((a, b) => a.name.localeCompare(b.name));

  return (
    <>
      <Title3 className={styles.heading}>SSH keys</Title3>
      <Text className={styles.lead}>
        Keys used to sign in to servers. Generated and copied keys are stored in HikariTerm's settings folder;
        linked keys stay where they are (for example in .ssh in your home folder). Passphrases are kept in
        your system credential store only if you ask.
      </Text>
      <div className={styles.toolbar}>
        <Button icon={<AddRegular />} onClick={() => setGenerating(true)}>
          Generate key…
        </Button>
        <Button icon={<ArrowImportRegular />} onClick={() => setImporting(true)}>
          Import or link key…
        </Button>
      </div>
      {notice && (
        <MessageBar intent={notice.intent} style={{ marginBottom: 12, maxWidth: 860 }}>
          <MessageBarBody>{notice.text}</MessageBarBody>
        </MessageBar>
      )}
      <div className={styles.list}>
        {config.keys.length === 0 && (
          <Text className={styles.empty}>
            No keys yet. Generate a new key or import one you already have.
          </Text>
        )}
        {config.keys.map((k) => (
          <Card key={k.id} className={styles.card}>
            <div className={styles.head}>
              <KeyRegular />
              <div className={styles.name}>
                <TextInput value={k.name} onCommit={(name) => name.trim() && rename(k.id, name.trim())} />
              </div>
              <Badge appearance="outline">{k.algorithm}</Badge>
              <Badge appearance="tint" color={k.encrypted ? "success" : "warning"}>
                {k.encrypted ? "Passphrase protected" : "No passphrase"}
              </Badge>
              <Badge appearance="tint" color="informative">
                {k.managed ? "Stored by HikariTerm" : "Linked file"}
              </Badge>
            </div>
            <div className={styles.mono}>{k.fingerprint}</div>
            <div className={styles.mono}>{k.path}</div>
            <div className={styles.actions}>
              <Button
                size="small"
                icon={<CopyRegular />}
                onClick={() => {
                  void writeText(k.public_key);
                  setNotice({ intent: "success", text: `Copied the public key of “${k.name}”.` });
                }}
              >
                Copy public key
              </Button>
              <Menu>
                <MenuTrigger disableButtonEnhancement>
                  <Button
                    size="small"
                    icon={busy === k.id ? <Spinner size="tiny" /> : <ServerRegular />}
                    disabled={busy !== null}
                  >
                    Install on server…
                  </Button>
                </MenuTrigger>
                <MenuPopover>
                  <MenuList>
                    {sshSessions.length === 0 && <MenuItem disabled>No saved SSH sessions</MenuItem>}
                    {sshSessions.map((s) => (
                      <MenuItem key={s.id} onClick={() => void install(k, s.id)}>
                        {s.name}
                      </MenuItem>
                    ))}
                  </MenuList>
                </MenuPopover>
              </Menu>
              {savedPassphrases.has(k.id) && (
                <Button
                  size="small"
                  onClick={() => {
                    void api.forgetKeyPassphrase(k.id).then(refreshSaved);
                  }}
                >
                  Forget saved passphrase
                </Button>
              )}
              <Button size="small" appearance="subtle" icon={<DeleteRegular />} onClick={() => remove(k)}>
                Delete
              </Button>
            </div>
          </Card>
        ))}
      </div>
      {generating && (
        <GenerateKeyDialog
          onClose={() => setGenerating(false)}
          onCreated={(k) => {
            addKey(k);
            setGenerating(false);
            refreshSaved();
          }}
        />
      )}
      {importing && (
        <ImportKeyDialog
          onClose={() => setImporting(false)}
          onImported={(k) => {
            addKey(k);
            setImporting(false);
            refreshSaved();
          }}
        />
      )}
      <ConfirmDialog request={confirm} onClose={() => setConfirm(null)} />
    </>
  );
}

function PassphraseFields(props: {
  passphrase: string;
  setPassphrase: (v: string) => void;
  confirm?: string;
  setConfirm?: (v: string) => void;
  remember: boolean;
  setRemember: (v: boolean) => void;
  hint?: string;
}) {
  return (
    <>
      <Field label="Passphrase" hint={props.hint}>
        <Input type="password" value={props.passphrase} onChange={(_, d) => props.setPassphrase(d.value)} />
      </Field>
      {props.setConfirm && (
        <Field
          label="Repeat passphrase"
          validationState={props.confirm && props.confirm !== props.passphrase ? "error" : "none"}
          validationMessage={
            props.confirm && props.confirm !== props.passphrase ? "The passphrases differ." : undefined
          }
        >
          <Input type="password" value={props.confirm} onChange={(_, d) => props.setConfirm?.(d.value)} />
        </Field>
      )}
      {props.passphrase && (
        <Checkbox
          checked={props.remember}
          onChange={(_, d) => props.setRemember(Boolean(d.checked))}
          label="Save the passphrase in Windows Credential Manager"
        />
      )}
    </>
  );
}

function GenerateKeyDialog({ onClose, onCreated }: { onClose: () => void; onCreated: (k: SshKey) => void }) {
  const styles = useStyles();
  const [name, setName] = useState("My key");
  const [keyType, setKeyType] = useState<KeyType>("ed25519");
  const [comment, setComment] = useState("hikariterm");
  const [passphrase, setPassphrase] = useState("");
  const [confirm, setConfirm] = useState("");
  const [remember, setRemember] = useState(false);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const valid = name.trim() !== "" && passphrase === confirm;
  const create = async () => {
    setWorking(true);
    setError(null);
    try {
      onCreated(
        await api.generateKey({
          name: name.trim(),
          keyType,
          comment: comment.trim(),
          passphrase: passphrase || undefined,
          rememberPassphrase: remember,
        }),
      );
    } catch (e) {
      setError(String(e));
      setWorking(false);
    }
  };

  return (
    <Dialog open onOpenChange={(_, d) => !d.open && !working && onClose()}>
      <DialogSurface style={{ maxWidth: 520 }}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (valid && !working) void create();
          }}
        >
          <DialogBody>
            <DialogTitle>Generate SSH key</DialogTitle>
            <DialogContent className={styles.fields}>
              <Field label="Name" required>
                <Input value={name} onChange={(_, d) => setName(d.value)} autoFocus />
              </Field>
              <Field label="Type">
                <Select value={keyType} onChange={(_, d) => setKeyType(d.value as KeyType)}>
                  <option value="ed25519">Ed25519 (recommended)</option>
                  <option value="ecdsa-p256">ECDSA P-256</option>
                  <option value="rsa-3072">RSA 3072</option>
                  <option value="rsa-4096">RSA 4096 (for older servers; slow to generate)</option>
                </Select>
              </Field>
              <Field label="Comment" hint="Shown next to the key on servers, e.g. you@this-pc.">
                <Input value={comment} onChange={(_, d) => setComment(d.value)} />
              </Field>
              <PassphraseFields
                passphrase={passphrase}
                setPassphrase={setPassphrase}
                confirm={confirm}
                setConfirm={setConfirm}
                remember={remember}
                setRemember={setRemember}
                hint="Recommended. Protects the key file if someone copies it."
              />
              {error && (
                <MessageBar intent="error">
                  <MessageBarBody>{error}</MessageBarBody>
                </MessageBar>
              )}
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={onClose} disabled={working}>
                Cancel
              </Button>
              <Button
                appearance="primary"
                type="submit"
                disabled={!valid || working}
                icon={working ? <Spinner size="tiny" /> : undefined}
              >
                {working ? "Generating…" : "Generate"}
              </Button>
            </DialogActions>
          </DialogBody>
        </form>
      </DialogSurface>
    </Dialog>
  );
}

function ImportKeyDialog({ onClose, onImported }: { onClose: () => void; onImported: (k: SshKey) => void }) {
  const styles = useStyles();
  const [path, setPath] = useState("");
  const [name, setName] = useState("");
  const [mode, setMode] = useState<"link" | "copy">("link");
  const [needsPassphrase, setNeedsPassphrase] = useState(false);
  const [passphrase, setPassphrase] = useState("");
  const [remember, setRemember] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [sshDir, setSshDir] = useState<string | undefined>();

  useEffect(() => {
    void api.sshPaths().then(
      (p) => setSshDir(p.opensshDir ?? undefined),
      () => {},
    );
  }, []);

  const browse = async () => {
    const picked = await openFileDialog({
      multiple: false,
      directory: false,
      defaultPath: sshDir,
      title: "Choose a private key",
    });
    if (typeof picked === "string") {
      setPath(picked);
      if (!name) setName(picked.split(/[\\/]/).pop() ?? "");
      setNeedsPassphrase(false);
      setError(null);
    }
  };

  const submit = async () => {
    setError(null);
    try {
      onImported(
        await api.importKey({
          path,
          name: name.trim() || path.split(/[\\/]/).pop() || "Key",
          copy: mode === "copy",
          passphrase: passphrase || undefined,
          rememberPassphrase: remember,
        }),
      );
    } catch (e) {
      if (String(e) === NEEDS_PASSPHRASE) {
        if (needsPassphrase && passphrase) setError("That passphrase is not right.");
        setNeedsPassphrase(true);
      } else {
        setError(String(e));
      }
    }
  };

  return (
    <Dialog open onOpenChange={(_, d) => !d.open && onClose()}>
      <DialogSurface style={{ maxWidth: 560 }}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (path) void submit();
          }}
        >
          <DialogBody>
            <DialogTitle>Import or link a key</DialogTitle>
            <DialogContent className={styles.fields}>
              <Field
                label="Private key file"
                hint="OpenSSH, PEM or PuTTY (.ppk). Choose the private key, not the .pub file."
              >
                <div className={styles.pathRow}>
                  <Input style={{ flexGrow: 1 }} value={path} onChange={(_, d) => setPath(d.value)} />
                  <Button icon={<FolderOpenRegular />} onClick={() => void browse()}>
                    Browse…
                  </Button>
                </div>
              </Field>
              <Field label="Name">
                <Input value={name} onChange={(_, d) => setName(d.value)} />
              </Field>
              <RadioGroup value={mode} onChange={(_, d) => setMode(d.value as "link" | "copy")}>
                <Radio value="link" label="Use the file where it is (changes to it are picked up)" />
                <Radio
                  value="copy"
                  label="Copy it into HikariTerm (PuTTY and PEM keys are converted to OpenSSH format)"
                />
              </RadioGroup>
              {needsPassphrase && (
                <PassphraseFields
                  passphrase={passphrase}
                  setPassphrase={setPassphrase}
                  remember={remember}
                  setRemember={setRemember}
                  hint="This key is protected with a passphrase."
                />
              )}
              {error && (
                <MessageBar intent="error">
                  <MessageBarBody>{error}</MessageBarBody>
                </MessageBar>
              )}
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={onClose}>
                Cancel
              </Button>
              <Button appearance="primary" type="submit" disabled={!path}>
                {mode === "copy" ? "Import" : "Link"}
              </Button>
            </DialogActions>
          </DialogBody>
        </form>
      </DialogSurface>
    </Dialog>
  );
}

// -------------------------------------------------------------- known hosts

export function KnownHostsSection() {
  const styles = useStyles();
  const [hosts, setHosts] = useState<KnownHost[] | null>(null);
  const [file, setFile] = useState("");

  const load = useCallback(() => {
    void api.listKnownHosts().then(setHosts, () => setHosts([]));
  }, []);
  useEffect(() => {
    load();
    void api.sshPaths().then(
      (p) => setFile(p.knownHosts),
      () => {},
    );
  }, [load]);

  return (
    <>
      <Title3 className={styles.heading}>Known hosts</Title3>
      <Text className={styles.lead}>
        Servers whose keys you have trusted in HikariTerm. Keys in your OpenSSH known_hosts file (.ssh in your
        home folder) are also trusted, but HikariTerm never changes that file. Removing an entry means you
        will be asked to confirm the server's key again next time.
      </Text>
      {file && <Caption1 className={styles.mono}>{file}</Caption1>}
      <div style={{ marginTop: 12 }}>
        {hosts === null ? (
          <Spinner size="small" />
        ) : hosts.length === 0 ? (
          <Text className={styles.empty}>No hosts trusted in HikariTerm yet.</Text>
        ) : (
          <table className={styles.table}>
            <thead>
              <tr>
                <th>Host</th>
                <th>Port</th>
                <th>Key type</th>
                <th>Fingerprint</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {hosts.map((h) => (
                <tr key={`${h.hosts} ${h.algorithm}`}>
                  <td>{h.host}</td>
                  <td>{h.port}</td>
                  <td>{h.algorithm}</td>
                  <td className={styles.mono}>{h.fingerprint}</td>
                  <td>
                    <Button
                      size="small"
                      appearance="subtle"
                      icon={<DeleteRegular />}
                      aria-label={`Remove ${h.host}`}
                      onClick={() => void api.removeKnownHost(h.host, h.port, h.algorithm).then(load)}
                    />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </>
  );
}
