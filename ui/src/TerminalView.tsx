import { useEffect, useRef, useState } from "react";
import {
  Button,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
} from "@fluentui/react-components";
import { Terminal, type ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { SearchAddon } from "@xterm/addon-search";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, type SessionEvent, type SessionInfo } from "./api";
import type { TargetSpec } from "./config/ssh";
import type { ResolvedTerminal } from "./config/types";
import { parseOsc7Cwd, sanitizePaste, validateExternalUrl } from "./paste";
import { isAppShortcut } from "./shortcuts";
import { terminals, type TerminalHandle } from "./terminals";

const isWindows = navigator.userAgent.includes("Windows");
const FALLBACK_FONTS = '"Cascadia Mono", Consolas, "Courier New", monospace';

/** What to start in this pane. */
export type Launch = {
  title: string;
  /** Saved session this pane came from, for settings and the tab title. */
  savedSessionId?: string;
} & ({ kind: "local"; profileId: string; cwd?: string } | { kind: "ssh"; target: TargetSpec; term?: string });

export interface TerminalViewProps {
  /** Workspace pane id, for the terminal registry. */
  paneId: string;
  launch: Launch;
  settings: ResolvedTerminal;
  theme: ITheme;
  visible: boolean;
  focused: boolean;
  onFocus: () => void;
  onOpened: (info: SessionInfo) => void;
  onExit: (code: number | null) => void;
  onTitle: (title: string) => void;
  onSize: (cols: number, rows: number) => void;
  /** Start the session again (Enter after it has ended). */
  onRestart: () => void;
  /** Current folder reported by the shell (OSC 7), as a path on that machine. */
  onCwd: (path: string) => void;
  /** Called when the selection changes ("" when cleared). */
  onSelection?: (text: string) => void;
  /** True when output arrives while the pane is hidden; false once it is shown again. */
  onActivity?: (active: boolean) => void;
}

// Fluent UI's focus manager (Tabster) moves focus to the next control on Tab
// before xterm sees the key. This tells it to leave Tab alone inside the
// terminal so the shell gets it (completion and so on).
const TABSTER_IGNORE_TAB = JSON.stringify({ focusable: { ignoreKeydown: { Tab: true } } });

/** A bare family name gets fallbacks; a full CSS list is used as is. */
function fontStack(family: string): string {
  return family.includes(",") ? family : `"${family.replace(/"/g, "")}", ${FALLBACK_FONTS}`;
}

type XtermWeight = Terminal["options"]["fontWeight"];

function applySettings(term: Terminal, s: ResolvedTerminal, theme: ITheme) {
  const o = term.options;
  o.fontFamily = fontStack(s.font_family);
  o.fontSize = s.font_size;
  o.fontWeight = s.font_weight as XtermWeight;
  o.fontWeightBold = s.font_weight_bold as XtermWeight;
  o.lineHeight = s.line_height;
  o.letterSpacing = s.letter_spacing;
  o.cursorStyle = s.cursor_style;
  o.cursorBlink = s.cursor_blink;
  o.scrollback = s.scrollback;
  o.wordSeparator = s.word_separators;
  o.drawBoldTextInBrightColors = s.bold_is_bright;
  o.minimumContrastRatio = s.minimum_contrast_ratio;
  o.theme = theme;
}

let audio: AudioContext | null = null;
function beep() {
  try {
    audio ??= new AudioContext();
    if (audio.state === "suspended") void audio.resume().catch(() => {});
    const osc = audio.createOscillator();
    const gain = audio.createGain();
    osc.frequency.value = 880;
    gain.gain.setValueAtTime(0.08, audio.currentTime);
    gain.gain.exponentialRampToValueAtTime(0.0001, audio.currentTime + 0.15);
    osc.connect(gain).connect(audio.destination);
    osc.start();
    osc.stop(audio.currentTime + 0.15);
  } catch {
    // No audio device; ignore.
  }
}

export function TerminalView(props: TerminalViewProps) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  // Latest props for callbacks created once in the mount effect.
  const propsRef = useRef(props);
  propsRef.current = props;
  // Whether this pane has reported unseen output.
  const activityRef = useRef(false);
  const [confirmPaste, setConfirmPaste] = useState<string | null>(null);

  // Create the terminal and start the shell once.
  useEffect(() => {
    const host = hostRef.current!;
    const wrap = wrapRef.current!;
    const term = new Terminal({
      allowProposedApi: true,
      windowsPty: isWindows ? { backend: "conpty" } : undefined,
    });
    applySettings(term, props.settings, props.theme);
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.loadAddon(new SearchAddon());
    term.loadAddon(
      new WebLinksAddon((e, uri) => {
        // Require Ctrl+Click (or Cmd+Click) so accidental clicks while focusing
        // or selecting terminal text never launch external URLs.
        if (!e.ctrlKey && !e.metaKey) return;
        const safe = validateExternalUrl(uri);
        if (safe) void openUrl(safe).catch(() => {});
      }),
    );
    term.loadAddon(new Unicode11Addon());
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
    const paneId = props.paneId;
    const safePasteText = (raw: string, askOnMultiline: boolean) => {
      const clean = sanitizePaste(raw);
      if (!clean) return;
      if (askOnMultiline && clean.includes("\n") && !term.modes.bracketedPasteMode) {
        setConfirmPaste(clean);
        return;
      }
      term.paste(clean);
    };
    const handle: TerminalHandle = {
      selection: () => term.getSelection(),
      paste: (text) => safePasteText(text, false),
      bracketedPaste: () => term.modes.bracketedPasteMode,
      focus: () => term.focus(),
      recentLines: (n) => {
        const buf = term.buffer.active;
        const end = buf.baseY + buf.cursorY;
        // Read a little extra so a wrapped line at the start is complete.
        const start = Math.max(0, end - n * 2);
        const lines: string[] = [];
        for (let i = start; i <= end; i++) {
          const line = buf.getLine(i);
          if (!line) continue;
          const text = line.translateToString(true);
          if (line.isWrapped && lines.length) lines[lines.length - 1] += text;
          else lines.push(text);
        }
        return lines.slice(-n);
      },
      // Declared below; only read after the session has opened.
      sessionId: () => sessionId,
    };
    terminals.set(paneId, handle);
    fitRef.current = fit;
    safeFit(fit);

    let sessionId: number | null = null;
    let closed = false;
    let ended = false;
    // Input sent before the session id is known (including ConPTY's startup
    // cursor-position reply) is queued, not dropped.
    const pending: string[] = [];
    const send = (data: string) => {
      if (ended) {
        // After the session ends, Enter starts it again.
        if (data === "\r") propsRef.current.onRestart();
        return;
      }
      if (sessionId === null) pending.push(data);
      else void api.writeSession(sessionId, data).catch(() => {});
    };
    const isSsh = props.launch.kind === "ssh";
    const end = (code: number | null, message: string) => {
      if (ended) return;
      ended = true;
      const again = isSsh ? "Press Enter to reconnect." : "Press Enter to start it again.";
      term.write(`\r\n\x1b[2m[${message}] ${again}\x1b[0m\r\n`);
      propsRef.current.onExit(code);
    };

    const copySelection = () => {
      if (!term.hasSelection()) return false;
      void writeText(term.getSelection());
      term.clearSelection();
      return true;
    };
    const paste = async () => {
      const text = await readText().catch(() => "");
      if (text) safePasteText(text, true);
    };

    // Intercept native textarea paste events so they also pass through
    // sanitizePaste (stripping \x1b[201~ and control chars) and multiline checks.
    const onNativePaste = (e: ClipboardEvent) => {
      const text = e.clipboardData?.getData("text/plain");
      if (!text) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      safePasteText(text, true);
    };
    host.addEventListener("paste", onNativePaste, true);

    term.attachCustomKeyEventHandler((e) => {
      if (e.type !== "keydown") return true;
      if (e.ctrlKey && e.shiftKey && e.code === "KeyC") {
        copySelection();
        return false;
      }
      if (e.ctrlKey && e.shiftKey && e.code === "KeyV") {
        void paste();
        return false;
      }
      return !isAppShortcut(e);
    });

    const onContextMenu = (e: MouseEvent) => {
      e.preventDefault();
      const mode = propsRef.current.settings.right_click;
      if (mode === "copy-paste") {
        if (!copySelection()) void paste();
      } else if (mode === "paste") {
        void paste();
      }
    };
    host.addEventListener("contextmenu", onContextMenu);

    const onPointerDown = () => propsRef.current.onFocus();
    wrap.addEventListener("pointerdown", onPointerDown, true);

    const disposables = [
      term.onData(send),
      term.onBinary(send),
      term.onTitleChange((t) => propsRef.current.onTitle(t)),
      // OSC 7: "file://host/path" from shells set up to report their folder.
      term.parser.registerOscHandler(7, (data) => {
        const cwd = parseOsc7Cwd(data);
        if (cwd) propsRef.current.onCwd(cwd);
        return true;
      }),
      term.onResize(({ cols, rows }) => {
        propsRef.current.onSize(cols, rows);
        if (sessionId !== null) void api.resizeSession(sessionId, cols, rows).catch(() => {});
      }),
      term.onSelectionChange(() => {
        propsRef.current.onSelection?.(term.hasSelection() ? term.getSelection() : "");
        if (propsRef.current.settings.copy_on_select && term.hasSelection()) {
          void writeText(term.getSelection());
        }
      }),
      term.onBell(() => {
        const bell = propsRef.current.settings.bell;
        if (bell === "sound") beep();
        if (bell === "visual") {
          wrap.classList.remove("bell-flash");
          void wrap.offsetWidth; // restart the animation
          wrap.classList.add("bell-flash");
        }
      }),
    ];

    const onEvent = (ev: SessionEvent) => {
      if (closed) return;
      switch (ev.type) {
        case "data":
          term.write(ev.data);
          if (!propsRef.current.visible && !activityRef.current) {
            activityRef.current = true;
            propsRef.current.onActivity?.(true);
          }
          break;
        case "exit": {
          const code = ev.code !== null ? ` with code ${ev.code}` : "";
          end(ev.code, isSsh ? `connection closed${code}` : `process exited${code}`);
          break;
        }
        case "error":
          term.write(`\r\n\x1b[31m${ev.message}\x1b[0m\r\n`);
          break;
      }
    };

    const initCols = term.cols;
    const initRows = term.rows;
    const { launch } = props;
    const opening =
      launch.kind === "local"
        ? api.openLocalSession(
            {
              profileId: launch.profileId,
              cwd: launch.cwd,
              title: launch.title,
              scrollback: props.settings.scrollback,
              cols: initCols,
              rows: initRows,
            },
            onEvent,
          )
        : api.openSshSession(
            {
              target: launch.target,
              title: launch.title,
              term: launch.term,
              scrollback: props.settings.scrollback,
              cols: initCols,
              rows: initRows,
            },
            onEvent,
          );
    opening
      .then((info) => {
        if (closed) {
          void api.closeSession(info.id);
          return;
        }
        sessionId = info.id;
        if (!ended) {
          if (term.cols !== initCols || term.rows !== initRows) {
            void api.resizeSession(info.id, term.cols, term.rows).catch(() => {});
          }
          for (const d of pending.splice(0)) void api.writeSession(info.id, d).catch(() => {});
        } else {
          pending.length = 0;
        }
        propsRef.current.onOpened(info);
        propsRef.current.onSize(term.cols, term.rows);
      })
      .catch((e) => {
        if (closed) return;
        term.write(`\x1b[31m${isSsh ? "Could not connect" : `Could not start ${launch.title}`}: ${e}\x1b[0m`);
        end(null, isSsh ? "not connected" : "not started");
      });

    const observer = new ResizeObserver(() => safeFit(fit));
    observer.observe(host);

    return () => {
      closed = true;
      observer.disconnect();
      host.removeEventListener("paste", onNativePaste, true);
      host.removeEventListener("contextmenu", onContextMenu);
      wrap.removeEventListener("pointerdown", onPointerDown, true);
      disposables.forEach((d) => d.dispose());
      if (sessionId !== null) void api.closeSession(sessionId).catch(() => {});
      term.dispose();
      termRef.current = null;
      if (terminals.get(paneId) === handle) terminals.delete(paneId);
    };
    // Runs once per pane; launch options never change for a pane.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Live settings updates.
  useEffect(() => {
    const term = termRef.current;
    if (!term) return;
    applySettings(term, props.settings, props.theme);
    const id = requestAnimationFrame(() => fitRef.current && safeFit(fitRef.current));
    return () => cancelAnimationFrame(id);
  }, [props.settings, props.theme]);

  // Refit and focus when shown or focused.
  useEffect(() => {
    if (!props.visible) return;
    if (activityRef.current) {
      activityRef.current = false;
      propsRef.current.onActivity?.(false);
    }
    const id = requestAnimationFrame(() => {
      if (fitRef.current) safeFit(fitRef.current);
      if (props.focused) termRef.current?.focus();
    });
    return () => cancelAnimationFrame(id);
  }, [props.visible, props.focused]);

  return (
    <div
      ref={wrapRef}
      className="terminal-pane"
      data-tabster={TABSTER_IGNORE_TAB}
      style={{ padding: props.settings.padding, background: props.theme.background }}
    >
      <div ref={hostRef} className="terminal-host" />
      <Dialog
        open={confirmPaste !== null}
        onOpenChange={(_, d) => {
          if (!d.open) {
            setConfirmPaste(null);
            requestAnimationFrame(() => termRef.current?.focus());
          }
        }}
      >
        <DialogSurface style={{ maxWidth: 500 }}>
          <DialogBody>
            <DialogTitle>Paste multiple lines?</DialogTitle>
            <DialogContent>
              <p style={{ marginTop: 0 }}>
                This shell doesn't protect pasted text, so every line except the last will run immediately.
              </p>
              <pre
                style={{
                  margin: 0,
                  padding: "8px 10px",
                  maxHeight: 180,
                  overflow: "auto",
                  fontFamily: '"Cascadia Mono", Consolas, monospace',
                  fontSize: "12px",
                  whiteSpace: "pre-wrap",
                  wordBreak: "break-all",
                }}
              >
                {confirmPaste}
              </pre>
            </DialogContent>
            <DialogActions>
              <Button
                appearance="secondary"
                onClick={() => {
                  setConfirmPaste(null);
                  requestAnimationFrame(() => termRef.current?.focus());
                }}
              >
                Cancel
              </Button>
              <Button
                appearance="primary"
                onClick={() => {
                  if (confirmPaste) termRef.current?.paste(confirmPaste);
                  setConfirmPaste(null);
                  requestAnimationFrame(() => termRef.current?.focus());
                }}
              >
                Paste anyway
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </div>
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
