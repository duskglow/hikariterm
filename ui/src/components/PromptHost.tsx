import { useEffect, useRef, useState } from "react";
import {
  Button,
  Caption1,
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
  MessageBar,
  MessageBarBody,
  MessageBarTitle,
  tokens,
} from "@fluentui/react-components";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";

// Mirrors PromptRequest in src-tauri/src/ssh.rs.
type HostKeyStatus = { type: "unknown" } | { type: "changed"; file: string; line: number };

interface HostKeyRequest {
  type: "hostKey";
  label: string;
  host: string;
  port: number;
  algorithm: string;
  fingerprint: string;
  status: HostKeyStatus;
}

interface SecretRequest {
  type: "secret";
  kind: "password" | "passphrase";
  label: string;
  message: string;
  /** A previous attempt failed. */
  retry: boolean;
  /** False for one-off quick-connect sessions that cannot save passwords. */
  canRemember?: boolean;
}

interface KeyboardRequest {
  type: "keyboard";
  label: string;
  name: string;
  instructions: string;
  prompts: { prompt: string; echo: boolean }[];
}

interface PromptEvent {
  id: number;
  request: HostKeyRequest | SecretRequest | KeyboardRequest;
}

const useStyles = makeStyles({
  fields: { display: "flex", flexDirection: "column", gap: "12px" },
  facts: {
    display: "grid",
    gridTemplateColumns: "auto 1fr",
    columnGap: "16px",
    rowGap: "4px",
    marginBlock: "8px",
  },
  label: { color: tokens.colorNeutralForeground3 },
  mono: { fontFamily: '"Cascadia Mono", Consolas, monospace', wordBreak: "break-all" },
  danger: {
    backgroundColor: tokens.colorPaletteRedBackground3,
    color: tokens.colorNeutralForegroundOnBrand,
    ":hover": { backgroundColor: tokens.colorPaletteRedForeground1 },
  },
});

/**
 * Shows connection prompts from the backend one at a time: host key checks,
 * passwords and passphrases, and keyboard-interactive questions. Every
 * answer, including Cancel, goes back so the waiting connection can go on.
 */
export function PromptHost() {
  const [queue, setQueue] = useState<PromptEvent[]>([]);
  // What had focus (usually the terminal) before the first prompt opened.
  // The dialogs are unmounted rather than closed, so Fluent doesn't restore
  // focus by itself and it would otherwise end up on the page body.
  const returnFocus = useRef<HTMLElement | null>(null);

  useEffect(() => {
    const unlisten = listen<PromptEvent>("ssh-prompt", (e) => {
      if (!returnFocus.current && document.activeElement instanceof HTMLElement) {
        returnFocus.current = document.activeElement;
      }
      setQueue((q) => [...q, e.payload]);
    });
    const unlistenDismiss = listen<number>("ssh-prompt-dismiss", (e) => {
      setQueue((q) => q.filter((p) => p.id !== e.payload));
    });
    return () => {
      void unlisten.then((f) => f());
      void unlistenDismiss.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (queue.length > 0 || !returnFocus.current) return;
    // After the dialog has gone, and only if nothing else took focus meanwhile.
    const id = requestAnimationFrame(() => {
      const el = returnFocus.current;
      returnFocus.current = null;
      const idle = !document.activeElement || document.activeElement === document.body;
      if (idle && el && el.isConnected) el.focus();
    });
    return () => cancelAnimationFrame(id);
  }, [queue.length]);

  const current = queue[0];
  if (!current) return null;
  const answer = (value: unknown) => {
    void api.answerPrompt(current.id, value ?? null);
    setQueue((q) => q.filter((p) => p.id !== current.id));
  };

  const r = current.request;
  switch (r.type) {
    case "hostKey":
      return <HostKeyDialog key={current.id} prompt={r} onAnswer={answer} />;
    case "secret":
      return <SecretDialog key={current.id} prompt={r} onAnswer={answer} />;
    case "keyboard":
      return <KeyboardDialog key={current.id} prompt={r} onAnswer={answer} />;
  }
}

// ----------------------------------------------------------------- host key

function HostKeyDialog({ prompt, onAnswer }: { prompt: HostKeyRequest; onAnswer: (v: unknown) => void }) {
  const styles = useStyles();
  const changed = prompt.status.type === "changed";
  const [understood, setUnderstood] = useState(false);
  const where = `${prompt.host}${prompt.port !== 22 ? `:${prompt.port}` : ""}`;

  return (
    <Dialog open modalType="alert">
      <DialogSurface>
        <DialogBody>
          <DialogTitle>{changed ? "Host key has changed" : "Unknown host"}</DialogTitle>
          <DialogContent>
            {changed ? (
              <MessageBar intent="error" layout="multiline">
                <MessageBarBody>
                  <MessageBarTitle>Possible security problem.</MessageBarTitle>
                  The server at {where} identified itself with a different key than the one recorded before.
                  This happens when a server is reinstalled or its keys are rotated, but it is also what an
                  attacker intercepting the connection would look like. Only continue if you know why the key
                  changed.
                </MessageBarBody>
              </MessageBar>
            ) : (
              <p style={{ marginTop: 0 }}>
                HikariTerm has not connected to <strong>{where}</strong> before. Check that the fingerprint
                below matches the server's key before you trust it.
              </p>
            )}
            <div className={styles.facts}>
              <Caption1 className={styles.label}>Session</Caption1>
              <span>{prompt.label}</span>
              <Caption1 className={styles.label}>Key type</Caption1>
              <span>{prompt.algorithm}</span>
              <Caption1 className={styles.label}>Fingerprint</Caption1>
              <span className={styles.mono}>{prompt.fingerprint}</span>
              {prompt.status.type === "changed" && (
                <>
                  <Caption1 className={styles.label}>Old key</Caption1>
                  <span className={styles.mono}>
                    {prompt.status.file}, line {prompt.status.line}
                  </span>
                </>
              )}
            </div>
            {changed && (
              <Checkbox
                checked={understood}
                onChange={(_, d) => setUnderstood(Boolean(d.checked))}
                label="I know why this key changed and want to replace the saved one"
              />
            )}
          </DialogContent>
          <DialogActions>
            {changed ? (
              <>
                <Button appearance="primary" onClick={() => onAnswer("reject")}>
                  Cancel connection
                </Button>
                <Button
                  className={understood ? styles.danger : undefined}
                  disabled={!understood}
                  onClick={() => onAnswer("trustAndSave")}
                >
                  Replace key and connect
                </Button>
              </>
            ) : (
              <>
                <Button appearance="secondary" onClick={() => onAnswer("reject")}>
                  Cancel
                </Button>
                <Button appearance="secondary" onClick={() => onAnswer("trustOnce")}>
                  Connect once
                </Button>
                <Button appearance="primary" onClick={() => onAnswer("trustAndSave")}>
                  Trust and connect
                </Button>
              </>
            )}
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  );
}

// ------------------------------------------------------- password/passphrase

function SecretDialog({ prompt, onAnswer }: { prompt: SecretRequest; onAnswer: (v: unknown) => void }) {
  const styles = useStyles();
  const [value, setValue] = useState("");
  const [remember, setRemember] = useState(false);
  const what = prompt.kind === "passphrase" ? "Key passphrase" : "Password";

  return (
    <Dialog open modalType="alert">
      <DialogSurface style={{ maxWidth: 460 }}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            onAnswer({ value, remember });
          }}
        >
          <DialogBody>
            <DialogTitle>
              {what} for {prompt.label}
            </DialogTitle>
            <DialogContent className={styles.fields}>
              {prompt.retry && (
                <MessageBar intent="warning">
                  <MessageBarBody>That didn't work. Try again.</MessageBarBody>
                </MessageBar>
              )}
              <Field label={prompt.message}>
                <Input type="password" value={value} onChange={(_, d) => setValue(d.value)} autoFocus />
              </Field>
              {prompt.canRemember !== false && (
                <Checkbox
                  checked={remember}
                  onChange={(_, d) => setRemember(Boolean(d.checked))}
                  label="Save in the system credential store once it works"
                />
              )}
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={() => onAnswer(null)}>
                Cancel
              </Button>
              <Button appearance="primary" type="submit">
                Continue
              </Button>
            </DialogActions>
          </DialogBody>
        </form>
      </DialogSurface>
    </Dialog>
  );
}

// ------------------------------------------------------ keyboard-interactive

function KeyboardDialog({ prompt, onAnswer }: { prompt: KeyboardRequest; onAnswer: (v: unknown) => void }) {
  const styles = useStyles();
  const [values, setValues] = useState<string[]>(() => prompt.prompts.map(() => ""));

  return (
    <Dialog open modalType="alert">
      <DialogSurface style={{ maxWidth: 480 }}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            onAnswer(values);
          }}
        >
          <DialogBody>
            <DialogTitle>{prompt.name || `Sign in to ${prompt.label}`}</DialogTitle>
            <DialogContent className={styles.fields}>
              {prompt.instructions && (
                <p style={{ margin: 0, whiteSpace: "pre-wrap" }}>{prompt.instructions}</p>
              )}
              {prompt.prompts.map((p, i) => (
                <Field key={i} label={p.prompt.trim()}>
                  <Input
                    type={p.echo ? "text" : "password"}
                    value={values[i]}
                    autoFocus={i === 0}
                    onChange={(_, d) => setValues((v) => v.map((x, j) => (j === i ? d.value : x)))}
                  />
                </Field>
              ))}
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={() => onAnswer(null)}>
                Cancel
              </Button>
              <Button appearance="primary" type="submit">
                Continue
              </Button>
            </DialogActions>
          </DialogBody>
        </form>
      </DialogSurface>
    </Dialog>
  );
}
