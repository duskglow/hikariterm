import { describe, expect, it } from "vitest";
import { composeUserMessage, tidyOutput } from "./assistant";

describe("composeUserMessage", () => {
  it("passes a plain question through", () => {
    expect(composeUserMessage("why?")).toBe("why?");
  });

  it("fences the selection and context, longer than any backticks inside", () => {
    const msg = composeUserMessage("What does this mean?", {
      selection: "run ```code``` failed",
      context: "line 1\nline 2",
      source: "SSH session",
      label: "x",
      paneId: "p",
    });
    expect(msg).toContain("Session: SSH session");
    expect(msg).toContain("````text\nrun ```code``` failed\n````");
    expect(msg).toContain("Recent output from the same terminal");
    expect(msg.endsWith("What does this mean?")).toBe(true);
  });

  it("leaves out context identical to the selection", () => {
    const msg = composeUserMessage("q", {
      selection: "abc",
      context: "abc\n",
      source: "s",
      label: "l",
      paneId: "p",
    });
    expect(msg).not.toContain("Recent output");
  });
});

describe("tidyOutput", () => {
  it("drops blank lines left by screen clears and squeezes runs", () => {
    expect(tidyOutput(["", "", "a", "", "", "", "b  ", "", ""])).toBe("a\n\nb");
    expect(tidyOutput(["", ""])).toBe("");
  });
});
