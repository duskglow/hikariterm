import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import type { ReactNode } from "react";
import {
  Button,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
} from "@fluentui/react-components";
import { listen } from "@tauri-apps/api/event";
import { api, type Conflict, type TransferEvent } from "./api";

export interface TransferView extends TransferEvent {
  /** Bytes per second, smoothed. */
  speed: number;
}

interface TransfersContextValue {
  transfers: TransferView[];
  active: number;
  panelOpen: boolean;
  setPanelOpen: (open: boolean) => void;
  /** Uploads local files/folders into a remote folder, asking about name clashes first. */
  upload: (sessionId: number, localPaths: string[], remoteDir: string) => Promise<void>;
  /** Downloads remote files/folders into a local folder, asking about name clashes first. */
  download: (sessionId: number, remotePaths: string[], localDir: string) => Promise<void>;
  cancel: (id: number) => void;
  clearFinished: () => void;
}

const TransfersContext = createContext<TransfersContextValue | null>(null);

export function useTransfers(): TransfersContextValue {
  const ctx = useContext(TransfersContext);
  if (!ctx) throw new Error("useTransfers must be used inside <TransfersProvider>");
  return ctx;
}

export const isFinished = (t: TransferEvent) =>
  t.state === "done" || t.state === "skipped" || t.state === "failed" || t.state === "cancelled";

export function baseName(path: string): string {
  return (
    path
      .replace(/[\\/]+$/, "")
      .split(/[\\/]/)
      .pop() ?? path
  );
}

interface ConflictRequest {
  names: string[];
  where: string;
  resolve: (c: Conflict | null) => void;
}

export function TransfersProvider({ children }: { children: ReactNode }) {
  const [map, setMap] = useState<Map<number, TransferView>>(new Map());
  const [panelOpen, setPanelOpen] = useState(false);
  const [conflicts, setConflicts] = useState<ConflictRequest[]>([]);
  // Previous sample per transfer, for the speed estimate.
  const samples = useRef(new Map<number, { bytes: number; time: number; speed: number }>());

  useEffect(() => {
    const unlisten = listen<TransferEvent>("transfer", (e) => {
      const t = e.payload;
      const now = performance.now();
      const prev = samples.current.get(t.id);
      let speed = prev?.speed ?? 0;
      if (prev && now > prev.time && t.bytes >= prev.bytes) {
        const instant = ((t.bytes - prev.bytes) * 1000) / (now - prev.time);
        speed = prev.speed ? prev.speed * 0.7 + instant * 0.3 : instant;
      }
      if (isFinished(t)) {
        samples.current.delete(t.id);
      } else {
        samples.current.set(t.id, { bytes: t.bytes, time: now, speed });
      }
      setMap((m) => new Map(m).set(t.id, { ...t, speed: isFinished(t) ? 0 : speed }));
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, []);

  const ask = useCallback(
    (names: string[], where: string) =>
      new Promise<Conflict | null>((resolve) => setConflicts((q) => [...q, { names, where, resolve }])),
    [],
  );

  const upload = useCallback(
    async (sessionId: number, localPaths: string[], remoteDir: string) => {
      if (localPaths.length === 0) return;
      const existing = await api.sftpExisting(sessionId, remoteDir, localPaths.map(baseName));
      let policy: Conflict = "rename";
      if (existing.length) {
        const answer = await ask(existing, remoteDir);
        if (!answer) return;
        policy = answer;
      }
      await api.startUpload(sessionId, localPaths, remoteDir, policy);
      setPanelOpen(true);
    },
    [ask],
  );

  const download = useCallback(
    async (sessionId: number, remotePaths: string[], localDir: string) => {
      if (remotePaths.length === 0) return;
      const existing = await api.localExisting(localDir, remotePaths.map(baseName));
      let policy: Conflict = "rename";
      if (existing.length) {
        const answer = await ask(existing, localDir);
        if (!answer) return;
        policy = answer;
      }
      await api.startDownload(sessionId, remotePaths, localDir, policy);
      setPanelOpen(true);
    },
    [ask],
  );

  const cancel = useCallback((id: number) => void api.cancelTransfer(id), []);
  const clearFinished = useCallback(
    () => setMap((m) => new Map([...m].filter(([, t]) => !isFinished(t)))),
    [],
  );

  const transfers = useMemo(() => [...map.values()].sort((a, b) => b.id - a.id), [map]);
  const active = transfers.filter((t) => !isFinished(t)).length;

  const conflict = conflicts[0] ?? null;
  const answer = (c: Conflict | null) => {
    if (!conflict) return;
    const head = conflict;
    setConflicts((q) => q.filter((x) => x !== head));
    head.resolve(c);
  };

  return (
    <TransfersContext.Provider
      value={{ transfers, active, panelOpen, setPanelOpen, upload, download, cancel, clearFinished }}
    >
      {children}
      <Dialog open={conflict !== null} onOpenChange={(_, d) => !d.open && answer(null)}>
        <DialogSurface style={{ maxWidth: 520 }}>
          <DialogBody>
            <DialogTitle>
              {conflict && conflict.names.length === 1
                ? `“${conflict.names[0]}” already exists`
                : `${conflict?.names.length} items already exist`}
            </DialogTitle>
            <DialogContent>
              <p style={{ marginTop: 0 }}>
                In <code>{conflict?.where}</code>:
              </p>
              <ul style={{ margin: 0, paddingLeft: 20 }}>
                {conflict?.names.slice(0, 8).map((n) => (
                  <li key={n}>{n}</li>
                ))}
                {conflict && conflict.names.length > 8 && <li>and {conflict.names.length - 8} more</li>}
              </ul>
              <p>
                With Replace or Skip existing, folders are merged and the choice applies to files inside them.
                Keep both saves a separate copy with a numbered name.
              </p>
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={() => answer(null)}>
                Cancel
              </Button>
              <Button appearance="secondary" onClick={() => answer("skip")}>
                Skip existing
              </Button>
              <Button appearance="secondary" onClick={() => answer("rename")}>
                Keep both
              </Button>
              <Button appearance="primary" onClick={() => answer("overwrite")}>
                Replace
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </TransfersContext.Provider>
  );
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}
