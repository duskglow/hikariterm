import { describe, expect, it } from "vitest";
import { isLocalAddress, parseOsc7Cwd, quotePathForShell, sanitizePaste, validateExternalUrl } from "./paste";

describe("paste and URL security helpers", () => {
  it("strips bracketed-paste breakout markers, control chars, and BiDi overrides", () => {
    expect(sanitizePaste("echo hi\x1b[201~evil\r\n")).toBe("echo hievil\n");
    expect(sanitizePaste("a\x9b201~b\x03c\x15d\u202Ee")).toBe("abcde");
    expect(sanitizePaste("line1\r\n\tline2\rline3")).toBe("line1\n\tline2\nline3");
  });

  it("quotes dropped local paths safely per shell family", () => {
    expect(quotePathForShell("C:\\tmp\\$(calc).txt", "powershell")).toBe("'C:\\tmp\\$(calc).txt'");
    expect(quotePathForShell("C:\\tmp\\it's.txt", "powershell")).toBe("'C:\\tmp\\it''s.txt'");
    expect(quotePathForShell("/tmp/$(id)/a'b", "posix")).toBe("'/tmp/$(id)/a'\\''b'");
    expect(quotePathForShell("C:\\tmp\\%TEMP%&whoami", "cmd")).toBe('"C:\\tmp\\%%TEMP%%&whoami"');
    expect(quotePathForShell("/tmp/bad\nrm -rf /", "posix")).toBe("'/tmp/badrm -rf /'");
  });

  it("validates OSC 7 CWD paths strictly", () => {
    expect(parseOsc7Cwd("file://srv/home/alice/my%20dir")).toBe("/home/alice/my dir");
    expect(parseOsc7Cwd("file://srv/home/alice/../../etc")).toBeNull();
    expect(parseOsc7Cwd("file://srv/home/alice/%00evil")).toBeNull();
    expect(parseOsc7Cwd("file://srv/home/alice/\u202Eevil")).toBeNull();
    expect(parseOsc7Cwd("http://srv/home/alice")).toBeNull();
  });

  it("validates external URLs to http/https only", () => {
    expect(validateExternalUrl("https://example.com/a?b=1")).toBe("https://example.com/a?b=1");
    expect(validateExternalUrl("http://127.0.0.1:8080/")).toBe("http://127.0.0.1:8080/");
    expect(validateExternalUrl("file:///C:/Windows/System32/calc.exe")).toBeNull();
    expect(validateExternalUrl("javascript:alert(1)")).toBeNull();
    expect(validateExternalUrl("ms-msdt:/id")).toBeNull();
  });

  it("classifies local addresses without 127.* domain bypass", () => {
    expect(isLocalAddress("", "ollama")).toBe(true);
    expect(isLocalAddress("", "anthropic")).toBe(false);
    expect(isLocalAddress("http://127.0.0.1:11434", "openai")).toBe(true);
    expect(isLocalAddress("http://localhost:8080/v1", "openai")).toBe(true);
    expect(isLocalAddress("http://[::1]:8080/v1", "openai")).toBe(true);
    expect(isLocalAddress("https://127.evil.com/v1", "openai")).toBe(false);
    expect(isLocalAddress("https://127.0.0.1.evil.com/v1", "openai")).toBe(false);
  });
});
