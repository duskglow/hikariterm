import type { AiPreset } from "../config/types";

/** Quick questions offered for a selection; users can add their own in settings. */
export const BUILTIN_PRESETS: AiPreset[] = [
  { id: "explain", name: "What does this mean?", prompt: "What does this mean?" },
  {
    id: "fix",
    name: "How do I fix this?",
    prompt:
      "How do I fix this? Start with the most likely cause, then give the commands to check and fix it.",
  },
  {
    id: "command",
    name: "Explain this command",
    prompt: "Explain what this command does, part by part, and point out anything risky.",
  },
  {
    id: "summarize",
    name: "Summarize output",
    prompt: "Summarize this output: what happened, and anything that needs attention.",
  },
];
