// Split-pane layout as a binary tree. The tree only produces rectangles: the
// terminals are rendered as a flat list positioned by those rectangles, so
// restructuring the tree never remounts a terminal (which would kill its shell).

export type SplitDir = "row" | "column"; // row: side by side, column: stacked

export type PaneNode =
  | { kind: "leaf"; id: string }
  | { kind: "split"; id: string; dir: SplitDir; ratio: number; a: PaneNode; b: PaneNode };

/** Fractions of the container, 0..1. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface Divider {
  splitId: string;
  dir: SplitDir;
  /** The split's whole area, used to turn a drag position into a ratio. */
  area: Rect;
  /** Position of the divider line itself (a zero-width or zero-height rect). */
  line: Rect;
}

export const MIN_RATIO = 0.1;

export function leaf(id: string): PaneNode {
  return { kind: "leaf", id };
}

export function leafIds(node: PaneNode): string[] {
  return node.kind === "leaf" ? [node.id] : [...leafIds(node.a), ...leafIds(node.b)];
}

export function layout(root: PaneNode): { panes: Map<string, Rect>; dividers: Divider[] } {
  const panes = new Map<string, Rect>();
  const dividers: Divider[] = [];
  const walk = (n: PaneNode, r: Rect) => {
    if (n.kind === "leaf") {
      panes.set(n.id, r);
      return;
    }
    if (n.dir === "row") {
      const wa = r.w * n.ratio;
      walk(n.a, { x: r.x, y: r.y, w: wa, h: r.h });
      walk(n.b, { x: r.x + wa, y: r.y, w: r.w - wa, h: r.h });
      dividers.push({ splitId: n.id, dir: n.dir, area: r, line: { x: r.x + wa, y: r.y, w: 0, h: r.h } });
    } else {
      const ha = r.h * n.ratio;
      walk(n.a, { x: r.x, y: r.y, w: r.w, h: ha });
      walk(n.b, { x: r.x, y: r.y + ha, w: r.w, h: r.h - ha });
      dividers.push({ splitId: n.id, dir: n.dir, area: r, line: { x: r.x, y: r.y + ha, w: r.w, h: 0 } });
    }
  };
  walk(root, { x: 0, y: 0, w: 1, h: 1 });
  return { panes, dividers };
}

/** Splits `targetId` in two, putting `newId` after it (right or below). */
export function splitPane(
  root: PaneNode,
  targetId: string,
  newId: string,
  dir: SplitDir,
  splitId: string,
): PaneNode {
  const map = (n: PaneNode): PaneNode => {
    if (n.kind === "leaf") {
      return n.id === targetId ? { kind: "split", id: splitId, dir, ratio: 0.5, a: n, b: leaf(newId) } : n;
    }
    return { ...n, a: map(n.a), b: map(n.b) };
  };
  return map(root);
}

/** Removes a pane; its sibling takes the parent's place. Returns null when the last pane goes. */
export function removePane(root: PaneNode, id: string): PaneNode | null {
  if (root.kind === "leaf") return root.id === id ? null : root;
  const a = removePane(root.a, id);
  const b = removePane(root.b, id);
  if (!a) return b;
  if (!b) return a;
  return a === root.a && b === root.b ? root : { ...root, a, b };
}

export function setRatio(root: PaneNode, splitId: string, ratio: number): PaneNode {
  if (!Number.isFinite(ratio)) return root;
  const r = Math.min(1 - MIN_RATIO, Math.max(MIN_RATIO, ratio));
  const map = (n: PaneNode): PaneNode => {
    if (n.kind === "leaf") return n;
    if (n.id === splitId) return { ...n, ratio: r };
    return { ...n, a: map(n.a), b: map(n.b) };
  };
  return map(root);
}

export type Direction = "left" | "right" | "up" | "down";

/** The pane next to `fromId` in `dir`, chosen by overlap and distance. */
export function neighbor(root: PaneNode, fromId: string, dir: Direction): string | undefined {
  const { panes } = layout(root);
  const from = panes.get(fromId);
  if (!from) return undefined;
  const eps = 1e-6;
  let best: { id: string; score: number } | undefined;
  for (const [id, r] of panes) {
    if (id === fromId) continue;
    let gap: number;
    let overlap: number;
    switch (dir) {
      case "left":
        gap = from.x - (r.x + r.w);
        overlap = Math.min(from.y + from.h, r.y + r.h) - Math.max(from.y, r.y);
        break;
      case "right":
        gap = r.x - (from.x + from.w);
        overlap = Math.min(from.y + from.h, r.y + r.h) - Math.max(from.y, r.y);
        break;
      case "up":
        gap = from.y - (r.y + r.h);
        overlap = Math.min(from.x + from.w, r.x + r.w) - Math.max(from.x, r.x);
        break;
      case "down":
        gap = r.y - (from.y + from.h);
        overlap = Math.min(from.x + from.w, r.x + r.w) - Math.max(from.x, r.x);
        break;
    }
    if (gap < -eps || overlap <= eps) continue;
    const score = gap * 10 - overlap;
    if (!best || score < best.score) best = { id, score };
  }
  return best?.id;
}

/** Picks the split direction that keeps panes closest to square. */
export function autoSplitDir(rect: Rect, widthPx: number, heightPx: number): SplitDir {
  return rect.w * widthPx >= rect.h * heightPx ? "row" : "column";
}
