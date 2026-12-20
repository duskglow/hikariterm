// App updates: checking, downloading and installing new versions.
//
// Only release builds have an updater (see scripts/ci-config.mjs). The state
// lives at module level so the status-bar button and the settings page share
// it.
import { useEffect, useSyncExternalStore } from "react";
import { Button } from "@fluentui/react-components";
import { ArrowDownloadRegular } from "@fluentui/react-icons";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { api, type AppInfo, type ReleaseNotes } from "./api";

export type UpdateState =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "none"; checkedAt: number }
  | { kind: "available"; update: Update }
  | { kind: "downloading"; update: Update; done: number; total: number | null }
  | { kind: "installing"; update: Update }
  | { kind: "error"; during: "check" | "install"; message: string };

let state: UpdateState = { kind: "idle" };
let info: AppInfo | null = null;
let releaseNotes: ReleaseNotes | null = null;
const listeners = new Set<() => void>();

function notify() {
  listeners.forEach((l) => l());
}

function set(next: UpdateState) {
  state = next;
  notify();
}

function subscribe(l: () => void) {
  listeners.add(l);
  return () => listeners.delete(l);
}

let infoPromise: Promise<AppInfo> | null = null;
export function loadAppInfo(): Promise<AppInfo> {
  infoPromise ??= api
    .appInfo()
    .then((i) => {
      info = i;
      listeners.forEach((l) => l());
      return i;
    })
    .catch((e) => {
      infoPromise = null;
      throw e;
    });
  return infoPromise;
}

let notesPromise: Promise<ReleaseNotes | null> | null = null;
/** Pulls the latest release notes from the configured `latest.json` endpoint. */
export async function loadLatestReleaseNotes(force = false): Promise<ReleaseNotes | null> {
  if (!force && releaseNotes) return releaseNotes;
  if (notesPromise) return notesPromise;
  notesPromise = (async () => {
    const { updater } = await loadAppInfo();
    if (!updater) return null;
    const notes = await api.latestReleaseNotes();
    if (notes) {
      releaseNotes = notes;
      notify();
    }
    return notes;
  })()
    .catch(() => null)
    .finally(() => {
      notesPromise = null;
    });
  return notesPromise;
}

export function useUpdates(): {
  state: UpdateState;
  info: AppInfo | null;
  releaseNotes: ReleaseNotes | null;
} {
  const s = useSyncExternalStore(subscribe, () => state);
  const i = useSyncExternalStore(subscribe, () => info);
  const n = useSyncExternalStore(subscribe, () => releaseNotes);
  return { state: s, info: i, releaseNotes: n };
}

let checkingInFlight = false;

/** Asks the update server for a newer version. Quiet checks keep errors out of sight. */
export async function checkForUpdates(quiet = false): Promise<void> {
  if (
    checkingInFlight ||
    state.kind === "checking" ||
    state.kind === "downloading" ||
    state.kind === "installing"
  ) {
    return;
  }
  checkingInFlight = true;
  const before = state;
  try {
    const { updater } = await loadAppInfo();
    if (!updater) return;
    set({ kind: "checking" });
    const update = await check();
    if (before.kind === "available") await before.update.close().catch(() => {});
    if (update) {
      releaseNotes = {
        version: update.version,
        notes: (update.body ?? "").trim(),
        pubDate: update.date ?? null,
      };
      set({ kind: "available", update });
    } else {
      await loadLatestReleaseNotes(true);
      set({ kind: "none", checkedAt: Date.now() });
    }
  } catch (e) {
    set(quiet ? before : { kind: "error", during: "check", message: String(e) });
  } finally {
    checkingInFlight = false;
  }
}

/** Downloads and installs the available update, then restarts the app. */
export async function installUpdate(): Promise<void> {
  if (state.kind !== "available") return;
  const update = state.update;
  let done = 0;
  let total: number | null = null;
  set({ kind: "downloading", update, done, total });
  try {
    await update.downloadAndInstall((ev) => {
      if (ev.event === "Started") total = ev.data.contentLength ?? null;
      else if (ev.event === "Progress") done += ev.data.chunkLength;
      else set({ kind: "installing", update });
      if (ev.event !== "Finished") set({ kind: "downloading", update, done, total });
    });
    // On Windows the installer has already closed the app by now.
    await relaunch();
  } catch (e) {
    set({ kind: "error", during: "install", message: String(e) });
  }
}

/** Checks once, a little after startup, when the user allows it. */
export function useStartupUpdateCheck(enabled: boolean) {
  useEffect(() => {
    if (!enabled) return;
    const t = setTimeout(() => void checkForUpdates(true), 8000);
    return () => clearTimeout(t);
  }, [enabled]);
}

/** Status-bar button shown while an update is waiting. */
export function UpdateButton({ onOpen }: { onOpen: () => void }) {
  const { state } = useUpdates();
  if (state.kind !== "available" && state.kind !== "downloading" && state.kind !== "installing") return null;
  const label =
    state.kind === "available"
      ? `Update to ${state.update.version}`
      : state.kind === "downloading"
        ? `Downloading ${state.update.version}${state.total ? ` · ${Math.floor((state.done / state.total) * 100)}%` : ""}`
        : `Installing ${state.update.version}`;
  return (
    <Button size="small" appearance="subtle" icon={<ArrowDownloadRegular />} onClick={onOpen}>
      {label}
    </Button>
  );
}
