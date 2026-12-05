import { describe, expect, it } from "vitest";
import { DEFAULT_TERMINAL, folderChain, resolveForSession, withSetting } from "./resolve";
import type { SessionTree } from "./types";

const tree: SessionTree = {
  folders: [
    { id: "a", name: "Work", terminal: { font_size: 16 } },
    { id: "b", name: "Prod", parent: "a", terminal: { color_scheme: "Dracula" } },
  ],
  sessions: [
    {
      id: "s",
      name: "db",
      folder: "b",
      connection: { type: "local", profile: "pwsh" },
      terminal: { scrollback: 50000 },
    },
  ],
};

describe("settings resolution", () => {
  it("uses defaults with no layers", () => {
    const r = resolveForSession({}, tree, undefined);
    expect(r.values).toEqual(DEFAULT_TERMINAL);
    expect(r.sources.font_size).toBe("Default");
  });

  it("applies global, folder chain, then session", () => {
    const r = resolveForSession({ font_size: 12, cursor_style: "block" }, tree, "s");
    expect(r.values.font_size).toBe(16);
    expect(r.sources.font_size).toBe("Folder: Work");
    expect(r.values.color_scheme).toBe("Dracula");
    expect(r.sources.color_scheme).toBe("Folder: Prod");
    expect(r.values.scrollback).toBe(50000);
    expect(r.sources.scrollback).toBe("This session");
    expect(r.values.cursor_style).toBe("block");
    expect(r.sources.cursor_style).toBe("Global");
  });

  it("orders the folder chain from the top and survives cycles", () => {
    expect(folderChain(tree, "b").map((f) => f.id)).toEqual(["a", "b"]);
    const cyclic: SessionTree = {
      sessions: [],
      folders: [
        { id: "x", name: "x", parent: "y", terminal: {} },
        { id: "y", name: "y", parent: "x", terminal: {} },
      ],
    };
    expect(folderChain(cyclic, "x").length).toBe(2);
  });

  it("withSetting removes keys set to undefined", () => {
    expect(withSetting({ font_size: 3 }, "font_size", undefined)).toEqual({});
    expect(withSetting({}, "bell", "none")).toEqual({ bell: "none" });
  });
});
