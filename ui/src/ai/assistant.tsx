import { createContext, useCallback, useContext, useRef, useState } from "react";
import type { ReactNode } from "react";
import { api, type AiChatMessage, type AiEvent } from "../api";

/** Terminal text attached to a question. */
export interface Attachment {
  /** The selected text. */
  selection: string;
  /** Recent output from the same terminal, if included. */
  context: string | null;
  /** Describes the session to the model, e.g. "SSH session (bash)". */
  source: string;
  /** Shown to the user, e.g. "admin@web-01". */
  label: string;
  paneId: string;
  /** Saved session the pane came from, for its AI provider choice. */
  savedSessionId?: string;
}

export type TurnStatus = "waiting" | "thinking" | "streaming" | "done" | "error" | "cancelled" | "refused";

export interface Turn {
  id: string;
  role: "user" | "assistant";
  /** User: the question. Assistant: the answer so far. */
  text: string;
  attachment?: Attachment;
  // Assistant turns only:
  status?: TurnStatus;
  provider?: string;
  model?: string;
  local?: boolean;
  redacted?: number;
  fallback?: { from: string; to: string };
  refusal?: { category: string | null; explanation: string | null };
  error?: string;
  /** Pane the answer's commands are inserted into. */
  paneId?: string;
}

interface AssistantContextValue {
  turns: Turn[];
  /** Selection waiting for a question. */
  attachment: Attachment | null;
  setAttachment: (a: Attachment | null) => void;
  /** Provider chosen in the panel; undefined follows the session/default. */
  providerId: string | undefined;
  setProviderId: (id: string | undefined) => void;
  /**
   * Questions about HikariTerm itself: answered from the built-in user guide.
   * Changing it starts a new conversation.
   */
  help: boolean;
  setHelp: (help: boolean) => void;
  busy: boolean;
  ask: (question: string, providerFallback?: string) => void;
  stop: () => void;
  reset: () => void;
  open: boolean;
  setOpen: (open: boolean) => void;
}

const AssistantContext = createContext<AssistantContextValue | null>(null);

export function useAssistant(): AssistantContextValue {
  const ctx = useContext(AssistantContext);
  if (!ctx) throw new Error("useAssistant must be used inside <AssistantProvider>");
  return ctx;
}

const fence = (text: string) => {
  // Use a fence longer than any backtick run inside the text.
  let longest = 2;
  for (const m of text.matchAll(/`+/g)) {
    if (m[0].length > longest) longest = m[0].length;
  }
  return "`".repeat(longest + 1);
};

/**
 * Terminal lines as context: drops leading/trailing blank lines (left by
 * screen clears) and squeezes runs of blank lines to one.
 */
export function tidyOutput(lines: string[]): string {
  const out: string[] = [];
  for (const line of lines.map((l) => l.trimEnd())) {
    if (!line && (out.length === 0 || out[out.length - 1] === "")) continue;
    out.push(line);
  }
  while (out.length && !out[out.length - 1]) out.pop();
  return out.join("\n");
}

/** The text sent to the model for a user turn. */
export function composeUserMessage(question: string, a?: Attachment): string {
  if (!a) return question;
  const f1 = fence(a.selection);
  const parts = [`Session: ${a.source}`, "", "Selected terminal text:", `${f1}text`, a.selection, f1];
  if (a.context && a.context.trim() && a.context.trim() !== a.selection.trim()) {
    const f2 = fence(a.context);
    parts.push("", "Recent output from the same terminal (oldest first):", `${f2}text`, a.context, f2);
  }
  parts.push("", question);
  return parts.join("\n");
}

function toApiMessages(turns: Turn[]): AiChatMessage[] {
  const out: AiChatMessage[] = [];
  for (let i = 0; i < turns.length; i++) {
    const t = turns[i];
    if (t.role === "user") {
      // Drop an earlier user turn whose paired assistant turn produced no text
      // (e.g., error/cancel/empty refusal) so providers never receive consecutive
      // user messages. Always keep the final pending user turn.
      const next = turns[i + 1];
      if (next && next.role === "assistant" && !next.text.trim()) {
        i++;
        continue;
      }
      out.push({ role: "user", content: composeUserMessage(t.text, t.attachment) });
    } else if (t.text.trim()) {
      out.push({ role: "assistant", content: t.text });
    }
  }
  return out;
}

export function AssistantProvider({ children }: { children: ReactNode }) {
  const [turns, setTurns] = useState<Turn[]>([]);
  const [attachment, setAttachmentState] = useState<Attachment | null>(null);
  const [help, setHelpState] = useState(false);
  const helpRef = useRef(help);
  helpRef.current = help;
  const [providerId, setProviderId] = useState<string | undefined>();
  const [open, setOpen] = useState(false);
  const activeGenRef = useRef(0);
  const activeReqRef = useRef<{ gen: number; id: number | null; stopped: boolean } | null>(null);
  const turnsRef = useRef(turns);
  turnsRef.current = turns;

  const update = (id: string, patch: Partial<Turn> | ((t: Turn) => Partial<Turn>)) =>
    setTurns((ts) =>
      ts.map((t) => (t.id === id ? { ...t, ...(typeof patch === "function" ? patch(t) : patch) } : t)),
    );

  const ask = useCallback(
    (question: string, providerFallback?: string) => {
      const q = question.trim();
      if (!q) return;
      const gen = ++activeGenRef.current;
      activeReqRef.current = { gen, id: null, stopped: false };
      const userTurn: Turn = {
        id: crypto.randomUUID(),
        role: "user",
        text: q,
        attachment: attachment ?? undefined,
      };
      // Answers go back to the pane the conversation is about.
      const paneId =
        attachment?.paneId ?? [...turnsRef.current].reverse().find((t) => t.attachment)?.attachment?.paneId;
      const answer: Turn = {
        id: crypto.randomUUID(),
        role: "assistant",
        text: "",
        status: "waiting",
        paneId,
      };
      const history = [...turnsRef.current, userTurn];
      setTurns([...history, answer]);
      setAttachmentState(null);

      const finish = () => {
        if (activeReqRef.current?.gen === gen) activeReqRef.current = null;
      };

      const onEvent = (e: AiEvent) => {
        if (activeGenRef.current !== gen) return;
        switch (e.type) {
          case "started":
            update(answer.id, { provider: e.provider, model: e.model, local: e.local });
            break;
          case "redacted":
            update(answer.id, { redacted: e.count });
            break;
          case "model":
            update(answer.id, { model: e.model });
            break;
          case "thinking":
            update(answer.id, (t) => (t.status === "waiting" ? { status: "thinking" } : {}));
            break;
          case "text":
            update(answer.id, (t) => ({ text: t.text + e.text, status: "streaming" }));
            break;
          case "fallback":
            update(answer.id, { fallback: { from: e.from, to: e.to } });
            break;
          case "refusal":
            update(answer.id, {
              refusal: { category: e.category, explanation: e.explanation },
              status: "refused",
            });
            break;
          case "done":
            update(answer.id, (t) => (t.status === "refused" ? {} : { status: "done" }));
            finish();
            break;
          case "error":
            update(answer.id, { status: "error", error: e.message });
            finish();
            break;
          case "cancelled":
            update(answer.id, { status: "cancelled" });
            finish();
            break;
        }
      };

      api
        .aiAsk(
          { providerId: providerId ?? providerFallback, messages: toApiMessages(history), help },
          onEvent,
        )
        .then(
          (id) => {
            const cur = activeReqRef.current;
            if (!cur || cur.gen !== gen || cur.stopped) {
              void api.aiCancel(id);
            } else {
              cur.id = id;
            }
          },
          (err) => {
            if (activeGenRef.current === gen) {
              update(answer.id, { status: "error", error: String(err) });
              finish();
            }
          },
        );
    },
    [attachment, providerId, help],
  );

  const stop = useCallback(() => {
    const cur = activeReqRef.current;
    if (!cur) return;
    cur.stopped = true;
    if (cur.id !== null) void api.aiCancel(cur.id);
  }, []);

  const reset = useCallback(() => {
    activeGenRef.current++;
    const cur = activeReqRef.current;
    activeReqRef.current = null;
    if (cur?.id !== null && cur?.id !== undefined) void api.aiCancel(cur.id);
    setTurns([]);
  }, []);

  // Help and terminal questions use different instructions, so switching
  // starts a new conversation.
  const setHelp = useCallback(
    (next: boolean) => {
      if (next === helpRef.current) return;
      reset();
      setHelpState(next);
      if (next) setAttachmentState(null);
    },
    [reset],
  );

  // Attaching terminal text means a question about it, not about HikariTerm.
  const setAttachment = useCallback(
    (a: Attachment | null) => {
      if (a && helpRef.current) setHelp(false);
      setAttachmentState(a);
    },
    [setHelp],
  );

  const busy = turns.some(
    (t) => t.role === "assistant" && ["waiting", "thinking", "streaming"].includes(t.status ?? ""),
  );

  return (
    <AssistantContext.Provider
      value={{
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
        open,
        setOpen,
      }}
    >
      {children}
    </AssistantContext.Provider>
  );
}
