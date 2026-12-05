import { describe, expect, it } from "vitest";
import { isShellLang, parseBlocks, parseInline } from "./markdown";

describe("markdown", () => {
  it("parses the blocks answers use", () => {
    const md = [
      "## Cause",
      "The port is **already** in use.",
      "",
      "1. Find the process",
      "2. Stop it",
      "",
      "```bash",
      "sudo lsof -i :8080",
      "```",
      "> note",
    ].join("\n");
    expect(parseBlocks(md)).toEqual([
      { kind: "heading", level: 2, text: "Cause" },
      { kind: "para", text: "The port is **already** in use." },
      { kind: "list", ordered: true, items: ["Find the process", "Stop it"] },
      { kind: "code", lang: "bash", text: "sudo lsof -i :8080", closed: true },
      { kind: "quote", text: "note" },
    ]);
  });

  it("treats an unfinished fence as code while streaming", () => {
    expect(parseBlocks("Run:\n```powershell\nGet-Process")).toEqual([
      { kind: "para", text: "Run:" },
      { kind: "code", lang: "powershell", text: "Get-Process", closed: false },
    ]);
  });

  it("parses inline code, emphasis and only http(s) links", () => {
    expect(
      parseInline("Use `kill -9` *carefully*, see [docs](https://x.io) or [bad](javascript:alert(1))"),
    ).toEqual([
      { kind: "text", text: "Use " },
      { kind: "code", text: "kill -9" },
      { kind: "text", text: " " },
      { kind: "italic", children: [{ kind: "text", text: "carefully" }] },
      { kind: "text", text: ", see " },
      { kind: "link", text: "docs", href: "https://x.io" },
      { kind: "text", text: " or [bad](javascript:alert(1))" },
    ]);
  });

  it("does not italicize snake_case words", () => {
    expect(parseInline("set max_tokens_value now")).toEqual([
      { kind: "text", text: "set max_tokens_value now" },
    ]);
  });

  it("knows shell languages", () => {
    expect(isShellLang("bash")).toBe(true);
    expect(isShellLang("")).toBe(true);
    expect(isShellLang("json")).toBe(false);
  });
});
