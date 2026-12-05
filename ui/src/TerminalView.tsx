import { useEffect, useRef } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { SearchAddon } from "@xterm/addon-search";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, type SessionInfo, type ShellProfile } from "./api";
import { hikariDark, hikariLight } from "./terminalThemes";

const isWindows = navigator.userAgent.includes("Windows");

export interface TerminalViewProps {
  profile: ShellProfile;
  active: boolean;
  dark: boolean;
  onOpened: (info: SessionInfo) => void;
  onExit: (code: number | null) => void;
  onTitle: (title: string) => void;
  onSize: (cols: number, rows: number) => void;
}

/** Keys the app handles itself; they are never sent to the shell. */
export function isAppShortcut(e: KeyboardEvent): boolean {
  if (e.ctrlKey && e.key === "Tab") return true;
  if (e.ctrlKey && e.shiftKey && ["T", "W", "C", "V"].includes(e.key.toUpperCase())) return true;
  return false;
}

export function TerminalView(props: TerminalViewProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  // Latest props for callbacks created once in the mount effect.
  const propsRef = useRef(props);
  propsRef.current = props;

  // Create the terminal and spawn the shell once.
  useEffect(() => {
    const host = hostRef.current!;
    const term = new Terminal({
      fontFamily: '"Cascadia Mono", "Cascadia Code", Consolas, "Courier New", monospace',
      fontSize: 14,
      lineHeight: 1.1,
      cursorBlink: true,
      cursorStyle: "bar",
      scrollback: 10000,
      allowProposedApi: true,
      theme: props.dark ? hikariDark : hikariLight,
      windowsPty: isWindows ? { backend: "conpty" } : undefined,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.loadAddon(new SearchAddon());
    term.loadAddon(new WebLinksAddon((_e, uri) => void openUrl(uri)));
    const unicode = new Unicode11Addon();
    term.loadAddon(unicode);
    term.unicode.activeVersion = "11";

    term.open(host);
    try {
      const webgl = new WebglAddon();
      webgl.onContextLoss(() => webgl.dispose());
      term.loadAddon(webgl);
    } catch {
      // Falls back to the DOM renderer.
    }
    termRef.current = term;
    fitRef.current = fit;
    safeFit(fit);

    let sessionId: number | null = null;
    let closed = false;
    // Input typed (or terminal replies such as ConPTY's cursor-position query)
    // before the session id is known is queued, not dropped.
    const pending: string[] = [];
    const send = (data: string) => {
      if (sessionId === null) pending.push(data);
      else void api.writeSession(sessionId, data).catch(() => {});
    };

    const copySelection = () => {
      if (!term.hasSelection()) return false;
      void writeText(term.getSelection());
      term.clearSelection();
      return true;
    };
    const paste = async () => {
      const text = await readText().catch(() => "");
      if (text) term.paste(text);
    };

    term.attachCustomKeyEventHandler((e) => {
      if (e.type !== "keydown") return true;
      if (e.ctrlKey && e.shiftKey && e.key.toUpperCase() === "C") {
        copySelection();
        return false;
      }
      if (e.ctrlKey && e.shiftKey && e.key.toUpperCase() === "V") {
        void paste();
        return false;
      }
      return !isAppShortcut(e);
    });

    // Right-click: copy if there is a selection, otherwise paste.
    const onContextMenu = (e: MouseEvent) => {
      e.preventDefault();
      if (!copySelection()) void paste();
    };
    host.addEventListener("contextmenu", onContextMenu);

    const disposables = [
      term.onData(send),
      term.onBinary(send),
      term.onTitleChange((t) => propsRef.current.onTitle(t)),
      term.onResize(({ cols, rows }) => {
        propsRef.current.onSize(cols, rows);
        if (sessionId !== null) void api.resizeSession(sessionId, cols, rows).catch(() => {});
      }),
    ];

    api
      .openLocalSession(props.profile.id, term.cols, term.rows, (ev) => {
        switch (ev.type) {
          case "data":
            term.write(ev.data);
            break;
          case "exit":
            term.write(
              `\r\n\x1b[2m[process exited${ev.code !== null ? ` with code ${ev.code}` : ""}]\x1b[0m\r\n`,
            );
            propsRef.current.onExit(ev.code);
            break;
          case "error":
            term.write(`\r\n\x1b[31m${ev.message}\x1b[0m\r\n`);
            break;
        }
      })
      .then((info) => {
        if (closed) {
          void api.closeSession(info.id);
          return;
        }
        sessionId = info.id;
        for (const d of pending.splice(0)) void api.writeSession(info.id, d).catch(() => {});
        propsRef.current.onOpened(info);
        propsRef.current.onSize(term.cols, term.rows);
      })
      .catch((e) => {
        term.write(`\x1b[31mFailed to start ${props.profile.name}: ${e}\x1b[0m\r\n`);
        propsRef.current.onExit(null);
      });

    const observer = new ResizeObserver(() => safeFit(fit));
    observer.observe(host);

    return () => {
      closed = true;
      observer.disconnect();
      host.removeEventListener("contextmenu", onContextMenu);
      disposables.forEach((d) => d.dispose());
      if (sessionId !== null) void api.closeSession(sessionId).catch(() => {});
      term.dispose();
      termRef.current = null;
    };
    // Runs once per tab; the profile of a tab never changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Refit and focus when the tab becomes visible.
  useEffect(() => {
    if (!props.active) return;
    const id = requestAnimationFrame(() => {
      if (fitRef.current) safeFit(fitRef.current);
      termRef.current?.focus();
    });
    return () => cancelAnimationFrame(id);
  }, [props.active]);

  useEffect(() => {
    if (termRef.current) termRef.current.options.theme = props.dark ? hikariDark : hikariLight;
  }, [props.dark]);

  return (
    <div
      ref={hostRef}
      className="terminal-pane"
      style={{
        visibility: props.active ? "visible" : "hidden",
        background: (props.dark ? hikariDark : hikariLight).background,
      }}
    />
  );
}

/** fit() throws or produces nonsense while the element has no size. */
function safeFit(fit: FitAddon) {
  try {
    const dims = fit.proposeDimensions();
    if (dims && dims.cols > 1 && dims.rows > 1) fit.fit();
  } catch {
    // ignore
  }
}
