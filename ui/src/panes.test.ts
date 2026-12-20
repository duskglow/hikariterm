import { describe, expect, it } from "vitest";
import { layout, leaf, leafIds, neighbor, removePane, setRatio, splitPane } from "./panes";

describe("pane tree", () => {
  // Layout:  [ a | b ]
  //          [   c   ]  (b split below... built step by step)
  const one = leaf("a");
  const two = splitPane(one, "a", "b", "row", "s1"); // a | b
  const three = splitPane(two, "b", "c", "column", "s2"); // a | (b / c)

  it("splits and lists panes in order", () => {
    expect(leafIds(three)).toEqual(["a", "b", "c"]);
  });

  it("lays out rectangles that tile the area", () => {
    const { panes, dividers } = layout(three);
    expect(panes.get("a")).toEqual({ x: 0, y: 0, w: 0.5, h: 1 });
    expect(panes.get("b")).toEqual({ x: 0.5, y: 0, w: 0.5, h: 0.5 });
    expect(panes.get("c")).toEqual({ x: 0.5, y: 0.5, w: 0.5, h: 0.5 });
    expect(dividers).toHaveLength(2);
  });

  it("removes a pane and promotes its sibling", () => {
    const r = removePane(three, "b")!;
    expect(leafIds(r)).toEqual(["a", "c"]);
    expect(layout(r).panes.get("c")).toEqual({ x: 0.5, y: 0, w: 0.5, h: 1 });
    expect(removePane(one, "a")).toBeNull();
  });

  it("clamps ratios and ignores non-finite values", () => {
    const r = setRatio(two, "s1", 0.99);
    expect(r.kind === "split" && r.ratio).toBe(0.9);
    expect(setRatio(two, "s1", Number.NaN)).toBe(two);
    expect(setRatio(two, "s1", Number.POSITIVE_INFINITY)).toBe(two);
  });

  it("finds neighbors", () => {
    expect(neighbor(three, "a", "right")).toBe("b");
    expect(neighbor(three, "b", "down")).toBe("c");
    expect(neighbor(three, "c", "up")).toBe("b");
    expect(neighbor(three, "c", "left")).toBe("a");
    expect(neighbor(three, "a", "left")).toBeUndefined();
  });
});
