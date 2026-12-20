// The UI half of the MCP server: approval dialogs, reading terminal text for
// the backend, and showing which sessions an MCP client can see or type into.

import { createContext, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  Badge,
  Button,
  Caption1,
  Checkbox,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  makeStyles,
  Menu,
  MenuDivider,
  MenuGroupHeader,
  MenuItem,
  MenuList,
  MenuPopover,
  MenuTrigger,
  MessageBar,
  MessageBarBody,
  MessageBarTitle,
  tokens,
} from "@fluentui/react-components";
import { BotRegular, DismissRegular, EyeRegular, KeyboardRegular } from "@fluentui/react-icons";
import { listen } from "@tauri-apps/api/event";
import { api, type McpSnapshot } from "./api";
import { formatVisibleControls } from "./paste";
import { terminals } from "./terminals";

// ------------------------------------------------------------------ state

interface Grant {
  /** When the grant ends (ms since epoch). */
  until: number;
}

interface McpContextValue {
  snapshot: McpSnapshot;
  reading: Map<number, Grant>;
  writing: Map<number, Grant>;
  /** Sessions read/written in the last few seconds, tracked independently. */
  recentRead: Set<number>;
  recentWrite: Set<number>;
  revoke: (sessionId?: number) => void;
}

const EMPTY: McpSnapshot = { connections: [], reading: [], writing: [] };
const ACTIVITY_MS = 6000;

const McpContext = createContext<McpContextValue>({
  snapshot: EMPTY,
  reading: new Map(),
  writing: new Map(),
  recentRead: new Set(),
  recentWrite: new Set(),
  revoke: () => {},
});

export const useMcp = () => useContext(McpContext);

export function McpProvider({ children }: { children: ReactNode }) {
  const [snap, setSnap] = useState<{ snapshot: McpSnapshot; at: number }>({
    snapshot: EMPTY,
    at: Date.now(),
  });
  const [recentRead, setRecentRead] = useState<Set<number>>(new Set());
  const [recentWrite, setRecentWrite] = useState<Set<number>>(new Set());
  const [tick, setTick] = useState(0);

  useEffect(() => {
    api
      .mcpStatus()
      .then((s) => setSnap({ snapshot: s.snapshot, at: Date.now() }))
      .catch(() => {});
    const readTimers = new Map<number, number>();
    const writeTimers = new Map<number, number>();
    const unlistenState = listen<McpSnapshot>("mcp-state", (e) =>
      setSnap({ snapshot: e.payload, at: Date.now() }),
    );
    const unlistenActivity = listen<{ sessionId: number; kind: "read" | "write" }>("mcp-activity", (e) => {
      const { sessionId, kind } = e.payload;
      if (kind === "write") {
        const prev = writeTimers.get(sessionId);
        if (prev !== undefined) window.clearTimeout(prev);
        setRecentWrite((s) => new Set(s).add(sessionId));
        const t = window.setTimeout(() => {
          writeTimers.delete(sessionId);
          setRecentWrite((s) => {
            const n = new Set(s);
            n.delete(sessionId);
            return n;
          });
        }, ACTIVITY_MS);
        writeTimers.set(sessionId, t);
      } else {
        const prev = readTimers.get(sessionId);
        if (prev !== undefined) window.clearTimeout(prev);
        setRecentRead((s) => new Set(s).add(sessionId));
        const t = window.setTimeout(() => {
          readTimers.delete(sessionId);
          setRecentRead((s) => {
            const n = new Set(s);
            n.delete(sessionId);
            return n;
          });
        }, ACTIVITY_MS);
        readTimers.set(sessionId, t);
      }
    });
    // Grants expire on their own; refresh the badges now and then.
    const tick = window.setInterval(() => setTick((n) => n + 1), 15000);
    return () => {
      void unlistenState.then((f) => f());
      void unlistenActivity.then((f) => f());
      window.clearInterval(tick);
      readTimers.forEach((t) => window.clearTimeout(t));
      writeTimers.forEach((t) => window.clearTimeout(t));
    };
  }, []);

  const value = useMemo<McpContextValue>(() => {
    const now = Date.now();
    const grants = (list: [number, number][]) =>
      new Map(
        list
          .map(([id, secs]): [number, Grant] => [id, { until: snap.at + secs * 1000 }])
          .filter(([, g]) => g.until > now),
      );
    return {
      snapshot: snap.snapshot,
      reading: grants(snap.snapshot.reading),
      writing: grants(snap.snapshot.writing),
      recentRead,
      recentWrite,
      revoke: (sessionId) => void api.mcpRevoke(sessionId),
    };
  }, [snap, recentRead, recentWrite, tick]);

  return <McpContext.Provider value={value}>{children}</McpContext.Provider>;
}

// --------------------------------------------------------- prompts & reads

type Approval =
  | { type: "connect"; client: string; transport: "local" | "http" }
  | { type: "read"; client: string; session: string; minutes: number }
  | { type: "write"; client: string; session: string; text: string; enter: boolean; minutes: number };

interface Envelope<T> {
  id: number;
  request: T;
}

/** Matches APPROVAL_TIMEOUT in mcp.rs: after this the backend has given up. */
const APPROVAL_TIMEOUT_MS = 120_000;

function linesFor(sessionId: number, lines: number): string[] | null {
  for (const handle of terminals.values()) {
    if (handle.sessionId() === sessionId) return handle.recentLines(lines);
  }
  return null;
}

/**
 * Asks the user about MCP requests one at a time, and answers the backend's
 * requests for terminal text from the on-screen buffer.
 */
export function McpHost() {
  const [queue, setQueue] = useState<(Envelope<Approval> & { at: number })[]>([]);
  const answeredIds = useRef(new Set<number>());

  useEffect(() => {
    const unlistenPrompt = listen<Envelope<Approval>>("mcp-prompt", (e) =>
      setQueue((q) => [...q, { ...e.payload, at: Date.now() }]),
    );
    const unlistenDismiss = listen<number>("mcp-prompt-dismiss", (e) =>
      setQueue((q) => q.filter((p) => p.id !== e.payload)),
    );
    const unlistenRead = listen<Envelope<{ sessionId: number; lines: number }>>("mcp-read", (e) => {
      const { id, request } = e.payload;
      void api.answerPrompt(id, linesFor(request.sessionId, request.lines));
    });
    // Drop prompts the backend has stopped waiting for.
    const sweep = window.setInterval(
      () => setQueue((q) => q.filter((p) => Date.now() - p.at < APPROVAL_TIMEOUT_MS)),
      5000,
    );
    return () => {
      void unlistenPrompt.then((f) => f());
      void unlistenDismiss.then((f) => f());
      void unlistenRead.then((f) => f());
      window.clearInterval(sweep);
    };
  }, []);

  const current = queue[0];
  if (!current) return null;
  const answer = (decision: "once" | "forAWhile" | "deny") => {
    if (answeredIds.current.has(current.id)) return;
    answeredIds.current.add(current.id);
    if (answeredIds.current.size > 200) answeredIds.current.clear();
    void api.answerPrompt(current.id, decision);
    setQueue((q) => q.filter((p) => p.id !== current.id));
  };
  return <ApprovalDialog key={current.id} approval={current.request} onAnswer={answer} />;
}

const useStyles = makeStyles({
  body: { display: "flex", flexDirection: "column", gap: "12px" },
  actions: { "& button": { whiteSpace: "nowrap" } },
  text: {
    fontFamily: '"Cascadia Mono", Consolas, monospace',
    fontSize: "13px",
    whiteSpace: "pre-wrap",
    wordBreak: "break-all",
    maxHeight: "240px",
    overflowY: "auto",
    padding: "8px 10px",
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground3,
    border: `1px solid ${tokens.colorNeutralStroke2}`,
  },
  hint: { color: tokens.colorNeutralForeground3 },
  danger: {
    backgroundColor: tokens.colorPaletteRedBackground3,
    color: tokens.colorNeutralForegroundOnBrand,
    ":hover": {
      backgroundColor: tokens.colorPaletteRedForeground1,
      color: tokens.colorNeutralForegroundOnBrand,
    },
  },
  badges: {
    position: "absolute",
    top: "6px",
    right: "18px",
    zIndex: 3,
    display: "flex",
    gap: "4px",
    pointerEvents: "auto",
  },
  outlineRead: {
    position: "absolute",
    inset: 0,
    pointerEvents: "none",
    zIndex: 2,
    boxShadow: `inset 0 0 0 2px ${tokens.colorBrandStroke1}`,
  },
  outlineWrite: {
    position: "absolute",
    inset: 0,
    pointerEvents: "none",
    zIndex: 2,
    boxShadow: `inset 0 0 0 2px ${tokens.colorPaletteRedBorderActive}`,
  },
});

function ApprovalDialog({
  approval,
  onAnswer,
}: {
  approval: Approval;
  onAnswer: (d: "once" | "forAWhile" | "deny") => void;
}) {
  const styles = useStyles();
  const [reviewed, setReviewed] = useState(false);

  let title: string;
  let body: ReactNode;
  let actions: ReactNode;
  switch (approval.type) {
    case "connect":
      title = `${approval.client} wants to connect`;
      body = (
        <>
          <p style={{ margin: 0 }}>
            An MCP client calling itself <strong>{approval.client}</strong> connected through{" "}
            {approval.transport === "http" ? "the local HTTP server" : "the HikariTerm bridge"}. If you allow
            it, it can see the list of open sessions (their titles only).
          </p>
          <Caption1 className={styles.hint}>
            Reading a session or typing into one needs your approval separately. If you didn't start an AI
            tool just now, deny this.
          </Caption1>
        </>
      );
      actions = (
        <>
          <Button appearance="secondary" onClick={() => onAnswer("deny")}>
            Deny
          </Button>
          <Button appearance="primary" onClick={() => onAnswer("once")}>
            Allow
          </Button>
        </>
      );
      break;
    case "read":
      title = `${approval.client} would like to read a session`;
      body = (
        <>
          <p style={{ margin: 0 }}>
            <strong>{approval.client}</strong> wants to read <strong>{approval.session}</strong>: the text on
            screen and in its scrollback.
          </p>
          <Caption1 className={styles.hint}>
            Anything visible there, including command output and file contents, will be sent to the client
            (and its AI provider). Likely secrets are masked if that's turned on in Settings › Claude & MCP.
          </Caption1>
        </>
      );
      actions = (
        <>
          <Button appearance="secondary" onClick={() => onAnswer("deny")}>
            Deny
          </Button>
          <Button appearance="secondary" onClick={() => onAnswer("once")}>
            Allow once
          </Button>
          <Button appearance="primary" onClick={() => onAnswer("forAWhile")}>
            Allow for {approval.minutes} min
          </Button>
        </>
      );
      break;
    case "write":
      title = `${approval.client} wants to type into a session`;
      body = (
        <>
          <MessageBar intent="error" layout="multiline">
            <MessageBarBody>
              <MessageBarTitle>This runs on your machine or server.</MessageBarTitle>
              Text typed into a shell can run commands, change or delete files, and use whatever access this
              session has. Only allow it if you understand exactly what it does.
            </MessageBarBody>
          </MessageBar>
          <div>
            <Caption1 className={styles.hint}>
              Into <strong>{approval.session}</strong>, {approval.client} will type ({approval.text.length}{" "}
              chars, {approval.text ? approval.text.split("\n").length : 0} line
              {approval.text.split("\n").length === 1 ? "" : "s"}):
            </Caption1>
            <div className={styles.text}>
              {approval.text ? formatVisibleControls(approval.text) : "(nothing)"}
            </div>
            <Caption1 className={styles.hint}>
              {approval.enter ? "…and then press Enter." : "Enter will not be pressed."}
            </Caption1>
          </div>
          <Checkbox
            checked={reviewed}
            onChange={(_, d) => setReviewed(Boolean(d.checked))}
            label="I've read this and want it typed"
          />
        </>
      );
      actions = (
        <>
          <Button appearance="primary" onClick={() => onAnswer("deny")}>
            Deny
          </Button>
          <Button disabled={!reviewed} onClick={() => onAnswer("once")}>
            Type it
          </Button>
          <Button
            className={reviewed ? styles.danger : undefined}
            disabled={!reviewed}
            title={`Later input to this session is typed without asking for ${approval.minutes} minutes`}
            onClick={() => onAnswer("forAWhile")}
          >
            Allow typing for {approval.minutes} min
          </Button>
        </>
      );
      break;
  }

  return (
    <Dialog open modalType="alert">
      <DialogSurface style={{ maxWidth: 560 }}>
        <DialogBody>
          <DialogTitle>{title}</DialogTitle>
          <DialogContent className={styles.body}>{body}</DialogContent>
          <DialogActions className={styles.actions}>{actions}</DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  );
}

// ------------------------------------------------------------ indicators

function minutesLeft(g: Grant | undefined): string {
  if (!g) return "";
  return ` · ${Math.max(1, Math.ceil((g.until - Date.now()) / 60000))} min`;
}

/** Outline and badges on a pane an MCP client can read or type into. */
export function McpPaneBadges({ sessionId }: { sessionId: number | undefined }) {
  const styles = useStyles();
  const { reading, writing, recentRead, recentWrite, revoke } = useMcp();
  if (sessionId === undefined) return null;
  const read = reading.get(sessionId);
  const write = writing.get(sessionId);
  const touchedRead = recentRead.has(sessionId);
  const touchedWrite = recentWrite.has(sessionId);
  if (!read && !write && !touchedRead && !touchedWrite) return null;
  const typing = Boolean(write) || touchedWrite;
  return (
    <>
      <div className={typing ? styles.outlineWrite : styles.outlineRead} />
      <div className={styles.badges}>
        {(read || touchedRead) && (
          <Badge appearance="filled" color="brand" icon={<EyeRegular />}>
            {read ? `MCP can read${minutesLeft(read)}` : "MCP read this"}
          </Badge>
        )}
        {(write || touchedWrite) && (
          <Badge appearance="filled" color="danger" icon={<KeyboardRegular />}>
            {write ? `MCP can type${minutesLeft(write)}` : "MCP typed here"}
          </Badge>
        )}
        {(read || write) && (
          <Button
            size="small"
            appearance="subtle"
            icon={<DismissRegular />}
            title="Revoke access to this session"
            aria-label="Revoke MCP access to this session"
            style={{ minWidth: 0, height: 20, padding: "0 2px" }}
            onClick={() => revoke(sessionId)}
          />
        )}
      </div>
    </>
  );
}

/** Status-bar button showing MCP connections, with revoke-all. */
export function McpStatusButton({ onOpenSettings }: { onOpenSettings: () => void }) {
  const { snapshot, reading, writing, revoke } = useMcp();
  const n = snapshot.connections.length;
  const grants = reading.size + writing.size;
  if (n === 0 && grants === 0) return null;
  return (
    <Menu>
      <MenuTrigger disableButtonEnhancement>
        <Button size="small" appearance="subtle" icon={<BotRegular />}>
          {`MCP: ${n} connected`}
          {writing.size > 0 ? " · can type" : ""}
        </Button>
      </MenuTrigger>
      <MenuPopover>
        <MenuList>
          <MenuGroupHeader>Connected clients</MenuGroupHeader>
          {snapshot.connections.map((c) => (
            <MenuItem key={c.connection} disabled>
              {c.name} {c.version} ({c.transport})
            </MenuItem>
          ))}
          {n === 0 && <MenuItem disabled>None</MenuItem>}
          <MenuDivider />
          <MenuItem icon={<DismissRegular />} onClick={() => revoke()}>
            Revoke all access
          </MenuItem>
          <MenuItem onClick={onOpenSettings}>Claude & MCP settings…</MenuItem>
        </MenuList>
      </MenuPopover>
    </Menu>
  );
}
