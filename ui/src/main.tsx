import { createRoot } from "react-dom/client";
import "@xterm/xterm/css/xterm.css";
import "./styles.css";
import { App } from "./App";
import { api } from "./api";

// A fresh page owns no sessions. Shells left over from before a reload would
// be invisible but still listed to MCP clients, so close them first.
const leftovers = await api.listSessions().catch(() => []);
await Promise.all(leftovers.map((s) => api.closeSession(s.id).catch(() => {})));

// No StrictMode: its double-run of effects would spawn every shell twice.
createRoot(document.getElementById("root")!).render(<App />);
