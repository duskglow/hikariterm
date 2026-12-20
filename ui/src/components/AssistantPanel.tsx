import { Fragment, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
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
  Link,
  makeStyles,
  MessageBar,
  MessageBarBody,
  Select,
  Spinner,
  Text,
  Textarea,
  ToggleButton,
  tokens,
  Tooltip,
} from "@fluentui/react-components";
import {
  ArrowEnterLeftRegular,
  ChatAddRegular,
  CopyRegular,
  DismissRegular,
  QuestionCircleRegular,
  SendRegular,
  ShieldCheckmarkRegular,
  SparkleRegular,
  StopRegular,
} from "@fluentui/react-icons";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useAssistant, type Turn } from "../ai/assistant";
import { isShellLang, parseBlocks, parseInline, type Inline } from "../ai/markdown";
import { BUILTIN_PRESETS } from "../ai/presets";
import { useSettings } from "../config/store";
import { isLocalAddress, sanitizePaste, validateExternalUrl } from "../paste";
import { terminals } from "../terminals";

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
  head: { display: "flex", alignItems: "center", gap: "6px", padding: "6px 6px 6px 10px" },
  title: {
    fontWeight: tokens.fontWeightSemibold,
    flexGrow: 1,
    flexShrink: 0,
    whiteSpace: "nowrap",
  },
  provider: { minWidth: 0, maxWidth: "170px" },
  scroll: {
    flexGrow: 1,
    overflowY: "auto",
    padding: "4px 12px 12px",
    display: "flex",
    flexDirection: "column",
    gap: "12px",
  },
  empty: {
    color: tokens.colorNeutralForeground3,
    padding: "8px 0",
    display: "flex",
    flexDirection: "column",
    gap: "8px",
  },
  userTurn: {
    alignSelf: "flex-end",
    maxWidth: "92%",
    backgroundColor: tokens.colorBrandBackground2,
    borderRadius: tokens.borderRadiusLarge,
    padding: "8px 10px",
    whiteSpace: "pre-wrap",
    wordBreak: "break-word",
  },
  answer: {
    lineHeight: "1.5",
    wordBreak: "break-word",
    "& p": { margin: "0 0 8px" },
    "& ul, & ol": { margin: "0 0 8px", paddingLeft: "20px" },
  },
  meta: {
    display: "flex",
    flexWrap: "wrap",
    gap: "6px",
    alignItems: "center",
    marginBottom: "4px",
    color: tokens.colorNeutralForeground3,
  },
  attachment: {
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground1,
    padding: "6px 8px",
  },
  attachmentText: {
    margin: "4px 0 0",
    maxHeight: "96px",
    overflow: "auto",
    fontFamily: '"Cascadia Mono", Consolas, monospace',
    fontSize: "12px",
    whiteSpace: "pre",
    color: tokens.colorNeutralForeground2,
  },
  code: {
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    borderRadius: tokens.borderRadiusMedium,
    margin: "0 0 8px",
    overflow: "hidden",
    backgroundColor: tokens.colorNeutralBackground1,
  },
  codeHead: {
    display: "flex",
    alignItems: "center",
    gap: "4px",
    padding: "2px 4px 2px 8px",
    borderBottom: `1px solid ${tokens.colorNeutralStroke3}`,
    color: tokens.colorNeutralForeground3,
  },
  codeLang: { flexGrow: 1, fontSize: "12px" },
  pre: {
    margin: 0,
    padding: "8px 10px",
    overflowX: "auto",
    fontFamily: '"Cascadia Mono", Consolas, monospace',
    fontSize: "12.5px",
    lineHeight: "1.45",
  },
  inlineCode: {
    fontFamily: '"Cascadia Mono", Consolas, monospace',
    fontSize: "0.92em",
    backgroundColor: tokens.colorNeutralBackground1,
    padding: "1px 4px",
    borderRadius: tokens.borderRadiusSmall,
  },
  quote: {
    borderLeft: `3px solid ${tokens.colorNeutralStroke1}`,
    margin: "0 0 8px",
    paddingLeft: "10px",
    color: tokens.colorNeutralForeground2,
  },
  composer: {
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
    padding: "8px",
    display: "flex",
    flexDirection: "column",
    gap: "6px",
  },
  presets: { display: "flex", flexWrap: "wrap", gap: "4px" },
  inputRow: { display: "flex", gap: "6px", alignItems: "flex-end" },
  input: { flexGrow: 1 },
  notice: { color: tokens.colorNeutralForeground3 },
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
});

interface AssistantPanelProps {
  width: number;
  onResize: (width: number) => void;
  onClose: () => void;
  /** Provider the focused session prefers, used unless one is picked here. */
  sessionProvider?: string;
  onOpenSettings: () => void;
}

export function AssistantPanel({
  width,
  onResize,
  onClose,
  sessionProvider,
  onOpenSettings,
}: AssistantPanelProps) {
  const styles = useStyles();
  const { config } = useSettings();
  const {
    turns,
    attachment,
    setAttachment,
    providerId,
    setProviderId,
    help,
    setHelp,
    busy,
    ask,
    stop,
    reset,
  } = useAssistant();
  const [question, setQuestion] = useState("");
  const scrollRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const providers = config.ai.providers;
  const presets = useMemo(() => [...BUILTIN_PRESETS, ...config.ai.presets], [config.ai.presets]);

  // Which provider a question goes to: picked here, else the session's, else the default.
  const effective =
    providers.find((p) => p.id === providerId) ??
    providers.find((p) => p.id === sessionProvider) ??
    providers.find((p) => p.id === config.ai.default_provider) ??
    providers[0];

  // Keep the newest text in view while answers stream.
  useEffect(() => {
    const el = scrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [turns]);

  useEffect(() => {
    if (attachment) inputRef.current?.focus();
  }, [attachment]);

  const send = (q: string) => {
    if (!q.trim() || busy || !effective) return;
    ask(q, effective.id);
    setQuestion("");
  };

  const startResize = (e: React.PointerEvent<HTMLDivElement>) => {
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const startX = e.clientX;
    const startW = width;
    const move = (ev: PointerEvent) =>
      onResize(Math.round(Math.min(900, Math.max(280, startW - (ev.clientX - startX)))));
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
    <aside className={styles.root} style={{ width }} aria-label="AI assistant">
      <div className={styles.grip} onPointerDown={startResize} role="separator" aria-orientation="vertical" />
      <div className={styles.head}>
        <SparkleRegular />
        <span className={styles.title}>{help ? "Help" : "Assistant"}</span>
        {providers.length > 0 && (
          <Tooltip
            content={help ? "Back to questions about terminal text" : "Ask about HikariTerm"}
            relationship="label"
          >
            <ToggleButton
              size="small"
              appearance="subtle"
              icon={<QuestionCircleRegular />}
              checked={help}
              onClick={() => {
                setHelp(!help);
                inputRef.current?.focus();
              }}
            />
          </Tooltip>
        )}
        {providers.length > 0 && (
          <Select
            size="small"
            className={styles.provider}
            aria-label="AI provider"
            value={providerId ?? ""}
            onChange={(_, d) => setProviderId(d.value || undefined)}
          >
            <option value="">{effective ? `${effective.name} (session/default)` : "Default"}</option>
            {providers.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </Select>
        )}
        <Tooltip content="New conversation" relationship="label">
          <Button
            size="small"
            appearance="subtle"
            icon={<ChatAddRegular />}
            disabled={turns.length === 0}
            onClick={reset}
          />
        </Tooltip>
        <Button
          size="small"
          appearance="subtle"
          icon={<DismissRegular />}
          aria-label="Close assistant"
          onClick={onClose}
        />
      </div>

      <div ref={scrollRef} className={styles.scroll}>
        {providers.length === 0 ? (
          <div className={styles.empty}>
            <Text>No AI provider is set up yet.</Text>
            <Text>
              Add Claude (Anthropic), an OpenAI-compatible server, or a local Ollama model in{" "}
              <Link onClick={onOpenSettings}>Settings › AI assistant</Link>.
            </Text>
          </div>
        ) : turns.length === 0 && help ? (
          <div className={styles.empty}>
            <Text>Ask how to do something in HikariTerm, for example “How do I add a jump host?”</Text>
            <Text>Answers come from the user guide built into this version.</Text>
            <div>
              <Button size="small" onClick={() => setHelp(false)}>
                Back to terminal questions
              </Button>
            </div>
          </div>
        ) : turns.length === 0 && !attachment ? (
          <div className={styles.empty}>
            <Text>Select text in a terminal and press Ctrl+Shift+A (or click “Ask AI”) to ask about it.</Text>
            <Text>You can also just type a question below.</Text>
            <div>
              <Button
                size="small"
                icon={<QuestionCircleRegular />}
                onClick={() => {
                  setHelp(true);
                  inputRef.current?.focus();
                }}
              >
                Ask about HikariTerm
              </Button>
            </div>
          </div>
        ) : null}
        {turns.map((t) =>
          t.role === "user" ? (
            <div key={t.id} className={styles.userTurn}>
              {t.attachment && <AttachmentCard label={t.attachment.label} text={t.attachment.selection} />}
              {t.text}
            </div>
          ) : (
            <AnswerView key={t.id} turn={t} />
          ),
        )}
      </div>

      {providers.length > 0 && (
        <div className={styles.composer}>
          {attachment && (
            <>
              <AttachmentCard
                label={attachment.label}
                text={attachment.selection}
                onRemove={() => setAttachment(null)}
                extra={
                  attachment.context !== null ? (
                    <Checkbox
                      size="medium"
                      checked
                      label={`Include recent output (${config.ai.context_lines} lines)`}
                      onChange={() => setAttachment({ ...attachment, context: null })}
                    />
                  ) : null
                }
              />
              <div className={styles.presets}>
                {presets.map((p) => (
                  <Button key={p.id} size="small" disabled={busy} onClick={() => send(p.prompt)}>
                    {p.name}
                  </Button>
                ))}
              </div>
            </>
          )}
          <div className={styles.inputRow}>
            <Textarea
              ref={inputRef}
              className={styles.input}
              resize="vertical"
              placeholder={
                help
                  ? "How do I… in HikariTerm?"
                  : attachment
                    ? "Ask about the selection…"
                    : "Ask a question…"
              }
              value={question}
              onChange={(_, d) => setQuestion(d.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  send(question);
                }
              }}
            />
            {busy ? (
              <Button icon={<StopRegular />} onClick={stop} aria-label="Stop" />
            ) : (
              <Button
                appearance="primary"
                icon={<SendRegular />}
                disabled={!question.trim()}
                onClick={() => send(question)}
                aria-label="Send"
              />
            )}
          </div>
          {effective && (
            <Caption1 className={styles.notice}>
              <ShieldCheckmarkRegular fontSize={12} />{" "}
              {isLocalAddress(effective.base_url, effective.kind)
                ? `Goes to ${effective.name} on this computer.`
                : `Goes to ${effective.name} over the internet${config.ai.redact ? "; secrets are masked first" : ""}.`}{" "}
              Nothing runs until you press Enter in the terminal.
            </Caption1>
          )}
        </div>
      )}
    </aside>
  );
}

function AttachmentCard({
  label,
  text,
  onRemove,
  extra,
}: {
  label: string;
  text: string;
  onRemove?: () => void;
  extra?: ReactNode;
}) {
  const styles = useStyles();
  const lines = text.split("\n").length;
  return (
    <div className={styles.attachment}>
      <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
        <Caption1 style={{ flexGrow: 1 }}>
          Selection from {label} · {lines} line{lines === 1 ? "" : "s"}
        </Caption1>
        {onRemove && (
          <Button
            size="small"
            appearance="subtle"
            icon={<DismissRegular />}
            aria-label="Remove selection"
            onClick={onRemove}
          />
        )}
      </div>
      <pre className={styles.attachmentText}>{text}</pre>
      {extra}
    </div>
  );
}

const STATUS_TEXT: Partial<Record<NonNullable<Turn["status"]>, string>> = {
  waiting: "Waiting for the model…",
  thinking: "Thinking…",
};

function AnswerView({ turn }: { turn: Turn }) {
  const styles = useStyles();
  const [confirmInsert, setConfirmInsert] = useState<string | null>(null);
  const terminal = turn.paneId ? terminals.get(turn.paneId) : undefined;

  const insert = (code: string) => {
    if (!terminal || !turn.paneId) return;
    // Strip control/escape sequences (including \x1b[201~ bracketed-paste
    // breakout) and trailing blank/whitespace-only lines before pasting.
    const text = sanitizePaste(code).replace(/(?:\n[ \t]*)+$/, "");
    if (!text) return;
    if (text.includes("\n") && !terminal.bracketedPaste()) {
      setConfirmInsert(text);
      return;
    }
    terminal.paste(text);
    terminal.focus();
  };

  return (
    <div>
      <div className={styles.meta}>
        <Caption1>{turn.model ?? turn.provider ?? "Assistant"}</Caption1>
        {turn.local !== undefined && (
          <Badge size="small" appearance="outline" color={turn.local ? "success" : "informative"}>
            {turn.local ? "local" : "cloud"}
          </Badge>
        )}
        {turn.redacted ? (
          <Badge size="small" appearance="tint" color="warning">
            {turn.redacted} secret{turn.redacted === 1 ? "" : "s"} masked
          </Badge>
        ) : null}
        {turn.fallback && (
          <Tooltip
            content={`${turn.fallback.from} declined; ${turn.fallback.to} answered instead.`}
            relationship="description"
          >
            <Badge size="small" appearance="tint">
              answered by {turn.fallback.to}
            </Badge>
          </Tooltip>
        )}
      </div>
      {STATUS_TEXT[turn.status ?? "done"] && !turn.text && (
        <Spinner size="extra-tiny" label={STATUS_TEXT[turn.status!]} labelPosition="after" />
      )}
      <div className={styles.answer}>
        <Markdown text={turn.text} onInsert={terminal ? insert : undefined} />
      </div>
      {turn.status === "refused" && (
        <MessageBar intent="warning">
          <MessageBarBody>
            The model declined to answer{turn.refusal?.category ? ` (${turn.refusal.category})` : ""}.
            {turn.refusal?.explanation ? ` ${turn.refusal.explanation}` : ""} Try rephrasing, or ask a
            different provider.
          </MessageBarBody>
        </MessageBar>
      )}
      {turn.status === "error" && (
        <MessageBar intent="error">
          <MessageBarBody>{turn.error}</MessageBarBody>
        </MessageBar>
      )}
      {turn.status === "cancelled" && <Caption1 className={styles.notice}>Stopped.</Caption1>}

      <Dialog open={confirmInsert !== null} onOpenChange={(_, d) => !d.open && setConfirmInsert(null)}>
        <DialogSurface style={{ maxWidth: 480 }}>
          <DialogBody>
            <DialogTitle>Insert several lines?</DialogTitle>
            <DialogContent>
              <p style={{ marginTop: 0 }}>
                This shell doesn't protect pasted text, so every line except the last runs as soon as it's
                inserted. Review the exact commands below first, or copy them and insert one at a time.
              </p>
              <pre className={styles.pre} style={{ maxHeight: 180, overflow: "auto" }}>
                {confirmInsert}
              </pre>
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={() => setConfirmInsert(null)}>
                Cancel
              </Button>
              <Button
                appearance="primary"
                onClick={() => {
                  if (confirmInsert && terminal) {
                    terminal.paste(confirmInsert);
                    terminal.focus();
                  }
                  setConfirmInsert(null);
                }}
              >
                Insert anyway
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </div>
  );
}

function Markdown({ text, onInsert }: { text: string; onInsert?: (code: string) => void }) {
  const styles = useStyles();
  const blocks = useMemo(() => parseBlocks(text), [text]);
  return (
    <>
      {blocks.map((b, i) => {
        switch (b.kind) {
          case "code":
            return (
              <div key={i} className={styles.code}>
                <div className={styles.codeHead}>
                  <span className={styles.codeLang}>{b.lang || "text"}</span>
                  <Tooltip content="Copy" relationship="label">
                    <Button
                      size="small"
                      appearance="subtle"
                      icon={<CopyRegular />}
                      onClick={() => void writeText(b.text)}
                    />
                  </Tooltip>
                  {onInsert && isShellLang(b.lang) && b.closed && (
                    <Tooltip content="Insert into the terminal (does not run it)" relationship="label">
                      <Button
                        size="small"
                        appearance="subtle"
                        icon={<ArrowEnterLeftRegular />}
                        onClick={() => onInsert(b.text)}
                      >
                        Insert
                      </Button>
                    </Tooltip>
                  )}
                </div>
                <pre className={styles.pre}>{b.text}</pre>
              </div>
            );
          case "heading":
            return (
              <p key={i}>
                <strong>{renderInline(parseInline(b.text), styles.inlineCode)}</strong>
              </p>
            );
          case "list": {
            const items = b.items.map((it, j) => (
              <li key={j}>{renderInline(parseInline(it), styles.inlineCode)}</li>
            ));
            return b.ordered ? <ol key={i}>{items}</ol> : <ul key={i}>{items}</ul>;
          }
          case "quote":
            return (
              <blockquote key={i} className={styles.quote}>
                {renderInline(parseInline(b.text), styles.inlineCode)}
              </blockquote>
            );
          case "para":
            return <p key={i}>{renderInline(parseInline(b.text), styles.inlineCode)}</p>;
        }
      })}
    </>
  );
}

function renderInline(nodes: Inline[], codeClass: string): ReactNode {
  return nodes.map((n, i) => {
    switch (n.kind) {
      case "text":
        return <Fragment key={i}>{n.text}</Fragment>;
      case "code":
        return (
          <code key={i} className={codeClass}>
            {n.text}
          </code>
        );
      case "bold":
        return <strong key={i}>{renderInline(n.children, codeClass)}</strong>;
      case "italic":
        return <em key={i}>{renderInline(n.children, codeClass)}</em>;
      case "link": {
        const safe = validateExternalUrl(n.href);
        if (!safe) return <Fragment key={i}>{n.text}</Fragment>;
        return (
          <Link key={i} onClick={() => void openUrl(safe).catch(() => {})} title={safe}>
            {n.text}
          </Link>
        );
      }
    }
  });
}
