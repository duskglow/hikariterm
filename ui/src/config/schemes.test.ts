import { describe, expect, it } from "vitest";
import { findScheme, importSchemes, isDarkColor } from "./schemes";

const wtScheme = {
  name: "Test WT",
  background: "#101010",
  foreground: "#EEEEEE",
  black: "#000000",
  red: "#aa0000",
  green: "#00aa00",
  yellow: "#aaaa00",
  blue: "#0000aa",
  purple: "#aa00aa",
  cyan: "#00aaaa",
  white: "#aaaaaa",
  brightRed: "#ff5555",
};

describe("color schemes", () => {
  it("imports a Windows Terminal scheme and fills gaps", () => {
    const [s] = importSchemes(JSON.stringify(wtScheme), "x");
    expect(s.name).toBe("Test WT");
    expect(s.foreground).toBe("#eeeeee");
    expect(s.magenta).toBe("#aa00aa");
    expect(s.bright_red).toBe("#ff5555");
    expect(s.bright_green).toBe("#00aa00");
    expect(s.cursor).toBe("#eeeeee");
  });

  it("imports the schemes array from a settings.json fragment", () => {
    const list = importSchemes(JSON.stringify({ schemes: [wtScheme, { ...wtScheme, name: "B" }] }), "x");
    expect(list.map((s) => s.name)).toEqual(["Test WT", "B"]);
  });

  it("rejects incomplete, null, or invalid-color schemes", () => {
    expect(() => importSchemes(JSON.stringify({ name: "bad", background: "#000" }), "x")).toThrow();
    expect(() => importSchemes("not json", "x")).toThrow();
    expect(() => importSchemes("null", "x")).toThrow();
    expect(() =>
      importSchemes(JSON.stringify({ ...wtScheme, background: "url(data:text/html,evil)" }), "x"),
    ).toThrow(/invalid color/i);
  });

  it("resolves system to the app theme", () => {
    expect(findScheme("system", [], true).name).toBe("Hikari Dark");
    expect(findScheme("system", [], false).name).toBe("Hikari Light");
    expect(findScheme("missing", [], true).name).toBe("Hikari Dark");
  });

  it("detects dark colors", () => {
    expect(isDarkColor("#101010")).toBe(true);
    expect(isDarkColor("#fafafa")).toBe(false);
  });
});
