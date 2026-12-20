// App-wide keyboard shortcuts. Matching uses `code` (physical key) so the
// shortcuts work on non-US layouts too.

export type ShortcutAction =
  | "new-tab"
  | "close-pane"
  | "next-tab"
  | "prev-tab"
  | "split-auto"
  | "split-right"
  | "split-down"
  | "focus-left"
  | "focus-right"
  | "focus-up"
  | "focus-down"
  | "toggle-sidebar"
  | "toggle-files"
  | "ask-ai"
  | "open-settings";

export function matchShortcut(e: KeyboardEvent): ShortcutAction | null {
  if (e.metaKey) return null;
  const { ctrlKey: ctrl, shiftKey: shift, altKey: alt, code } = e;
  if (ctrl && !alt && code === "Tab") return shift ? "prev-tab" : "next-tab";
  if (ctrl && shift && !alt) {
    if (code === "KeyT") return "new-tab";
    if (code === "KeyW") return "close-pane";
    if (code === "KeyB") return "toggle-sidebar";
    if (code === "KeyE") return "toggle-files";
    if (code === "KeyA") return "ask-ai";
  }
  if (ctrl && !shift && !alt && code === "Comma") return "open-settings";
  if (alt && shift && !ctrl) {
    if (code === "KeyD") return "split-auto";
    if (code === "Equal") return "split-right";
    if (code === "Minus") return "split-down";
  }
  if (alt && !shift && !ctrl) {
    if (code === "ArrowLeft") return "focus-left";
    if (code === "ArrowRight") return "focus-right";
    if (code === "ArrowUp") return "focus-up";
    if (code === "ArrowDown") return "focus-down";
  }
  return null;
}

/** Keys the terminal must not send to the shell. */
export function isAppShortcut(e: KeyboardEvent): boolean {
  if (matchShortcut(e)) return true;
  // Copy/paste are handled inside the terminal view.
  return e.ctrlKey && e.shiftKey && (e.code === "KeyC" || e.code === "KeyV");
}

export const SHORTCUT_HELP: [string, string][] = [
  ["Ctrl+Shift+T", "New tab"],
  ["Ctrl+Shift+W", "Close pane (or tab)"],
  ["Ctrl+Tab / Ctrl+Shift+Tab", "Next / previous tab"],
  ["Alt+Shift+D", "Split pane (automatic direction)"],
  ["Alt+Shift+=", "Split right"],
  ["Alt+Shift+-", "Split down"],
  ["Alt+Arrow keys", "Move focus between panes"],
  ["Ctrl+Shift+C / Ctrl+Shift+V", "Copy / paste"],
  ["Ctrl+Shift+B", "Show or hide the sidebar"],
  ["Ctrl+Shift+E", "Show or hide the Files panel (SSH sessions)"],
  ["Ctrl+Shift+A", "Ask the AI assistant about the selection (or open it)"],
  ["Ctrl+,", "Settings"],
];
