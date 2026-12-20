import { useCallback, useEffect, useState } from "react";
import {
  Badge,
  Button,
  Caption1,
  Card,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Field,
  makeStyles,
  MessageBar,
  MessageBarBody,
  MessageBarTitle,
  SpinButton,
  Switch,
  Text,
  Title3,
  tokens,
} from "@fluentui/react-components";
import {
  ArrowSyncRegular,
  CopyRegular,
  DismissRegular,
  EyeOffRegular,
  EyeRegular,
  FolderOpenRegular,
} from "@fluentui/react-icons";
import { listen } from "@tauri-apps/api/event";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { openPath } from "@tauri-apps/plugin-opener";
import { api, type McpAuditEntry, type McpStatus } from "../api";
import { useSettings } from "../config/store";
import type { McpSettings as McpSettingsT } from "../config/types";
import { useMcp } from "../mcp";

const useStyles = makeStyles({
  heading: { display: "block", marginBottom: "4px", marginTop: "28px" },
  first: { marginTop: 0 },
  lead: { display: "block", color: tokens.colorNeutralForeground3, marginBottom: "16px", maxWidth: "760px" },
  fields: { display: "flex", flexDirection: "column", gap: "14px", maxWidth: "640px" },
  row: { display: "flex", gap: "16px", alignItems: "end", flexWrap: "wrap" },
  hint: { color: tokens.colorNeutralForeground3 },
  code: {
    display: "flex",
    alignItems: "flex-start",
    gap: "6px",
    maxWidth: "860px",
    padding: "6px 6px 6px 10px",
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground3,
    border: `1px solid ${tokens.colorNeutralStroke2}`,
  },
  codeText: {
    flexGrow: 1,
    fontFamily: '"Cascadia Mono", Consolas, monospace',
    fontSize: "12px",
    whiteSpace: "pre-wrap",
    wordBreak: "break-all",
    alignSelf: "center",
  },
  card: { padding: "10px 14px", maxWidth: "860px" },
  audit: {
    borderCollapse: "collapse",
    fontSize: tokens.fontSizeBase200,
    width: "100%",
    maxWidth: "1100px",
    "& th": {
      textAlign: "left",
      fontWeight: tokens.fontWeightSemibold,
      padding: "4px 12px 4px 0",
      borderBottom: `1px solid ${tokens.colorNeutralStroke2}`,
    },
    "& td": { padding: "4px 12px 4px 0", verticalAlign: "top" },
  },
  detail: {
    fontFamily: '"Cascadia Mono", Consolas, monospace',
    wordBreak: "break-all",
    maxWidth: "420px",
  },
  danger: {
    backgroundColor: tokens.colorPaletteRedBackground3,
    color: tokens.colorNeutralForegroundOnBrand,
    ":hover": {
      backgroundColor: tokens.colorPaletteRedForeground1,
      color: tokens.colorNeutralForegroundOnBrand,
    },
  },
});

function CodeLine({ text, display }: { text: string; display?: string }) {
  const styles = useStyles();
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const t = window.setTimeout(() => setCopied(false), 1500);
    return () => window.clearTimeout(t);
  }, [copied]);
  return (
    <div className={styles.code}>
      <span className={styles.codeText}>{display ?? text}</span>
      <Button
        size="small"
        appearance="subtle"
        icon={<CopyRegular />}
        onClick={() => {
          void writeText(text)
            .then(() => setCopied(true))
            .catch(() => {});
        }}
      >
        {copied ? "Copied" : "Copy"}
      </Button>
    </div>
  );
}

function Minutes({
  label,
  value,
  onChange,
}: {
  label: string;
  value: number;
  onChange: (v: number) => void;
}) {
  return (
    <Field label={label} style={{ width: 200 }}>
      <SpinButton
        value={value}
        min={1}
        max={240}
        step={5}
        onChange={(_, d) => {
          const v = d.value ?? Number(d.displayValue);
          if (Number.isFinite(v)) onChange(Math.max(1, Math.min(240, Math.round(v))));
        }}
      />
    </Field>
  );
}

const ACTION_LABELS: Record<string, string> = {
  handshake: "Connected",
  connect: "Connection approval",
  disconnect: "Disconnected",
  list_sessions: "List sessions",
  read_session: "Read",
  search_session: "Search",
  wait_for_output: "Wait for output",
  send_input: "Type",
};

function outcomeColor(o: string): "success" | "danger" | "warning" | "informative" {
  if (o === "allowed") return "success";
  if (o === "denied") return "danger";
  if (o === "blocked") return "warning";
  return "informative";
}

export function McpSettingsSection() {
  const styles = useStyles();
  const { config, updateConfig } = useSettings();
  const mcp = config.mcp;
  const setMcp = (patch: Partial<McpSettingsT>) =>
    updateConfig((c) => ({ ...c, mcp: { ...c.mcp, ...patch } }));
  const { snapshot, reading, writing, revoke } = useMcp();

  const [status, setStatus] = useState<McpStatus | null>(null);
  const [token, setToken] = useState<string | null>(null);
  const [tokenError, setTokenError] = useState<string | null>(null);
  const [showToken, setShowToken] = useState(false);
  const [confirmWrite, setConfirmWrite] = useState(false);
  const [audit, setAudit] = useState<McpAuditEntry[]>([]);

  const refreshAudit = useCallback(
    () =>
      void api
        .mcpAudit(200)
        .then(setAudit)
        .catch(() => {}),
    [],
  );

  // Settings save and the server restarts asynchronously; keep the status fresh.
  useEffect(() => {
    let live = true;
    const load = () =>
      void api
        .mcpStatus()
        .then((s) => live && setStatus(s))
        .catch(() => {});
    load();
    const t = window.setInterval(load, 2000);
    return () => {
      live = false;
      window.clearInterval(t);
    };
  }, []);

  useEffect(refreshAudit, [refreshAudit]);

  useEffect(() => {
    const unlisten = listen<McpAuditEntry>("mcp-audit", (e) => {
      setAudit((prev) => [e.payload, ...prev].slice(0, 200));
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (!mcp.enabled || !mcp.http_enabled) {
      setToken(null);
      setShowToken(false);
      setTokenError(null);
      return;
    }
    if (token === null) {
      void api
        .mcpHttpToken()
        .then((t) => {
          setToken(t);
          setTokenError(null);
        })
        .catch((e) => setTokenError(String(e)));
    }
  }, [mcp.enabled, mcp.http_enabled, token]);

  const bridge = status?.bridgePath ?? "";
  const quoted = `"${bridge.replace(/"/g, '\\"')}"`;
  const desktopJson = JSON.stringify({ mcpServers: { hikariterm: { command: bridge } } }, null, 2);
  const httpUrl = status?.httpUrl ?? `http://127.0.0.1:${mcp.http_port}/mcp`;
  const masked = token ? `${token.slice(0, 4)}${"•".repeat(20)}` : "…";
  const httpCommand = (t: string) =>
    `claude mcp add --transport http hikariterm ${httpUrl} --header "Authorization: Bearer ${t}"`;

  return (
    <>
      <Title3 className={`${styles.heading} ${styles.first}`}>Claude & MCP</Title3>
      <Text className={styles.lead}>
        Let Claude Code, Claude Desktop or another MCP client look at your terminal sessions to help debug.
        You approve each client, and each session it wants to read. Typing into sessions is off unless you
        turn it on here, and every input is shown to you first. Everything is recorded in the audit log below.
      </Text>

      <div className={styles.fields}>
        <Switch
          checked={mcp.enabled}
          onChange={(_, d) => setMcp({ enabled: d.checked })}
          label="Turn on the MCP server"
        />
        {mcp.enabled && status && (
          <>
            {status.localError ? (
              <MessageBar intent="error" layout="multiline">
                <MessageBarBody>
                  <MessageBarTitle>The MCP server could not start.</MessageBarTitle>
                  {status.localError}. Another copy of HikariTerm may already be running it.
                </MessageBarBody>
              </MessageBar>
            ) : (
              <Caption1 className={styles.hint}>
                Listening at {status.endpoint} (only your user account can connect).
              </Caption1>
            )}
          </>
        )}
      </div>

      {mcp.enabled && (
        <>
          <Title3 className={styles.heading}>Connect a client</Title3>
          <Text className={styles.lead}>
            MCP clients start the small HikariTerm bridge program, which passes requests to this window. For
            Claude Code, run:
          </Text>
          {status && !status.bridgeFound && (
            <MessageBar intent="warning" style={{ maxWidth: 860, marginBottom: 8 }}>
              <MessageBarBody>
                The bridge wasn't found at {bridge}. In a development build, run{" "}
                <code>cargo build -p hikariterm-mcp</code>.
              </MessageBarBody>
            </MessageBar>
          )}
          <CodeLine text={`claude mcp add hikariterm -- ${quoted}`} />
          <Text className={styles.lead} style={{ marginTop: 14 }}>
            For Claude Desktop, add this to claude_desktop_config.json:
          </Text>
          <CodeLine text={desktopJson} />
        </>
      )}

      <Title3 className={styles.heading}>Permissions</Title3>
      <div className={styles.fields}>
        <Switch
          checked={mcp.redact}
          onChange={(_, d) => setMcp({ redact: d.checked })}
          label="Mask likely secrets (keys, tokens, passwords) in text sent to clients"
        />
        <div className={styles.row}>
          <Minutes
            label='"Allow for a while" lasts, minutes (reading)'
            value={mcp.read_minutes}
            onChange={(v) => setMcp({ read_minutes: v })}
          />
          <Minutes
            label='"Allow typing" lasts, minutes'
            value={mcp.write_minutes}
            onChange={(v) => setMcp({ write_minutes: v })}
          />
        </div>
        <Switch
          checked={mcp.allow_write}
          onChange={(_, d) => (d.checked ? setConfirmWrite(true) : setMcp({ allow_write: false }))}
          label="Let clients ask to type into sessions"
        />
        {mcp.allow_write && (
          <MessageBar intent="warning" layout="multiline">
            <MessageBarBody>
              Clients can ask to type into a session. You'll see the exact text before anything is typed,
              unless you allow typing for a while. Turning this off withdraws any typing you allowed.
            </MessageBarBody>
          </MessageBar>
        )}
      </div>

      <Title3 className={styles.heading}>HTTP server</Title3>
      <Text className={styles.lead}>
        For clients that connect over HTTP instead of starting the bridge. It listens on this computer only
        (127.0.0.1) and every request needs the access token.
      </Text>
      <div className={styles.fields}>
        <Switch
          checked={mcp.http_enabled}
          disabled={!mcp.enabled}
          onChange={(_, d) => setMcp({ http_enabled: d.checked })}
          label="Also serve MCP over HTTP"
        />
        {mcp.enabled && mcp.http_enabled && (
          <>
            <Field label="Port" style={{ width: 200 }}>
              <SpinButton
                value={mcp.http_port}
                min={1024}
                max={65535}
                onChange={(_, d) => {
                  const v = d.value ?? Number(d.displayValue);
                  if (Number.isFinite(v))
                    setMcp({ http_port: Math.max(1024, Math.min(65535, Math.round(v))) });
                }}
              />
            </Field>
            {status?.httpError ? (
              <MessageBar intent="error">
                <MessageBarBody>
                  Could not listen on port {mcp.http_port}: {status.httpError}
                </MessageBarBody>
              </MessageBar>
            ) : (
              <Caption1 className={styles.hint}>
                {status?.httpUrl ? `Listening at ${status.httpUrl}` : "Starting…"}
              </Caption1>
            )}
          </>
        )}
      </div>
      {mcp.enabled && mcp.http_enabled && token && (
        <div style={{ marginTop: 14, display: "flex", flexDirection: "column", gap: 8 }}>
          <Text>Access token</Text>
          <div className={styles.row} style={{ alignItems: "center" }}>
            <div style={{ flexGrow: 1, maxWidth: 640 }}>
              <CodeLine text={token} display={showToken ? token : masked} />
            </div>
            <Button
              icon={showToken ? <EyeOffRegular /> : <EyeRegular />}
              onClick={() => setShowToken((s) => !s)}
            >
              {showToken ? "Hide" : "Show"}
            </Button>
            <Button
              icon={<ArrowSyncRegular />}
              title="Clients using the old token stop working"
              onClick={() =>
                void api
                  .mcpRegenerateToken()
                  .then((t) => {
                    setToken(t);
                    setTokenError(null);
                  })
                  .catch((e) => setTokenError(String(e)))
              }
            >
              New token
            </Button>
          </div>
          {tokenError && (
            <MessageBar intent="error">
              <MessageBarBody>{tokenError}</MessageBarBody>
            </MessageBar>
          )}
          <Text>Claude Code command</Text>
          <CodeLine text={httpCommand(token)} display={httpCommand(showToken ? token : masked)} />
          <Caption1 className={styles.hint}>
            Note: running a command with the token in a shell may save it in your shell history.
          </Caption1>
        </div>
      )}

      <Title3 className={styles.heading}>Current access</Title3>
      <Card className={styles.card}>
        {snapshot.connections.length === 0 && reading.size === 0 && writing.size === 0 ? (
          <Caption1 className={styles.hint}>No clients are connected.</Caption1>
        ) : (
          <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
            {snapshot.connections.map((c) => (
              <Text key={c.connection}>
                {c.name} {c.version} <Caption1 className={styles.hint}>via {c.transport}</Caption1>
              </Text>
            ))}
            <Caption1 className={styles.hint}>
              {reading.size} session{reading.size === 1 ? "" : "s"} readable for a while, {writing.size}{" "}
              allowed to type
            </Caption1>
            <div>
              <Button icon={<DismissRegular />} onClick={() => revoke()}>
                Revoke all access
              </Button>
            </div>
          </div>
        )}
      </Card>

      <Title3 className={styles.heading}>Audit log</Title3>
      <div className={styles.row} style={{ marginBottom: 10 }}>
        <Button icon={<ArrowSyncRegular />} onClick={refreshAudit}>
          Refresh
        </Button>
        {status && (
          <Button
            icon={<FolderOpenRegular />}
            onClick={() => void openPath(status.auditFile.replace(/[\\/][^\\/]*$/, "")).catch(() => {})}
          >
            Open folder
          </Button>
        )}
      </div>
      {audit.length === 0 ? (
        <Caption1 className={styles.hint}>Nothing yet.</Caption1>
      ) : (
        <table className={styles.audit}>
          <thead>
            <tr>
              <th>Time</th>
              <th>Client</th>
              <th>Request</th>
              <th>Session</th>
              <th>Outcome</th>
              <th>Details</th>
            </tr>
          </thead>
          <tbody>
            {audit.map((e, i) => (
              <tr key={`${e.time}-${i}`}>
                <td style={{ whiteSpace: "nowrap" }}>{new Date(e.time).toLocaleString()}</td>
                <td>
                  {e.client} <Caption1 className={styles.hint}>#{e.connection}</Caption1>
                </td>
                <td>{ACTION_LABELS[e.action] ?? e.action}</td>
                <td>{e.session ?? ""}</td>
                <td>
                  <Badge appearance="tint" color={outcomeColor(e.outcome)}>
                    {e.outcome}
                  </Badge>
                </td>
                <td className={styles.detail}>{e.detail ?? ""}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      <Dialog open={confirmWrite} onOpenChange={(_, d) => setConfirmWrite(d.open)}>
        <DialogSurface style={{ maxWidth: 520 }}>
          <DialogBody>
            <DialogTitle>Let MCP clients type into sessions?</DialogTitle>
            <DialogContent>
              <MessageBar intent="error" layout="multiline">
                <MessageBarBody>
                  <MessageBarTitle>Typed text can run commands.</MessageBarTitle>
                  An AI client that can type into a shell can change or delete files, restart services, or use
                  any access the session has — on this machine or on servers you're connected to. AI tools
                  make mistakes, and text they read (logs, web pages, files) can try to steer them.
                </MessageBarBody>
              </MessageBar>
              <p>You'll still see and approve each input, unless you choose to allow typing for a while.</p>
            </DialogContent>
            <DialogActions>
              <Button appearance="primary" onClick={() => setConfirmWrite(false)}>
                Keep it off
              </Button>
              <Button
                className={styles.danger}
                onClick={() => {
                  setMcp({ allow_write: true });
                  setConfirmWrite(false);
                }}
              >
                Turn on
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </>
  );
}
