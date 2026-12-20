import { describe, expect, it } from "vitest";
import { parseQuickConnect, targetFor } from "./ssh";
import type { SavedSession, SessionTree, SshConnection } from "./types";

const ssh = (id: string, jump?: string): SavedSession & { connection: SshConnection } => ({
  id,
  name: id,
  terminal: {},
  connection: { type: "ssh", host: `${id}.example`, port: 22, user: "me", agent: true, keepalive: 30, jump },
});

describe("ssh targets", () => {
  it("follows valid jump chains and rejects loops", () => {
    const a = ssh("a", "b");
    const b = ssh("b", "c");
    const c = ssh("c");
    const validTree: SessionTree = { folders: [], sessions: [a, b, c] };
    const t = targetFor(a, validTree);
    expect(t.host).toBe("a.example");
    expect(t.secretId).toBe("a");
    expect(t.jump?.host).toBe("b.example");
    expect(t.jump?.jump?.host).toBe("c.example");
    expect(t.jump?.jump?.jump).toBeUndefined();

    const loopC = ssh("c", "a"); // loops back to a
    const cyclicTree: SessionTree = { folders: [], sessions: [a, b, loopC] };
    expect(() => targetFor(a, cyclicTree)).toThrow(/cycle/i);
  });

  it("parses quick connect text", () => {
    expect(parseQuickConnect("root@10.0.0.5")).toEqual({ user: "root", host: "10.0.0.5", port: 22 });
    expect(parseQuickConnect(" admin@web.example:2222 ")).toEqual({
      user: "admin",
      host: "web.example",
      port: 2222,
    });
    expect(parseQuickConnect("me@[fe80::1]:22")).toEqual({ user: "me", host: "fe80::1", port: 22 });
    expect(parseQuickConnect("no-user-host")).toBeNull();
    expect(parseQuickConnect("u@h:99999")).toBeNull();
  });
});
