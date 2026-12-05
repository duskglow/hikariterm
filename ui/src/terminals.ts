// Live terminals by pane id, so other parts of the UI (the assistant) can
// read a pane's selection or paste into it without holding xterm objects.

export interface TerminalHandle {
  /** Current selection, or "" when nothing is selected. */
  selection(): string;
  /** Pastes like the user would: bracketed when the shell asked for it. */
  paste(text: string): void;
  /** True when the shell turned on bracketed paste, so pasted newlines don't run lines. */
  bracketedPaste(): boolean;
  focus(): void;
  /**
   * The last `n` lines up to the cursor, as shown on screen, with wrapped
   * lines joined back together. Read from the terminal's own buffer, so it
   * is exact even for shells that redraw with cursor movement (ConPTY).
   */
  recentLines(n: number): string[];
  /** Backend session id, once the session has started. */
  sessionId(): number | null;
}

export const terminals = new Map<string, TerminalHandle>();
