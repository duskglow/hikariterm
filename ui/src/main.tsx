import { createRoot } from "react-dom/client";
import "@xterm/xterm/css/xterm.css";
import "./styles.css";
import { App } from "./App";

// No StrictMode: its double-run of effects would spawn every shell twice.
createRoot(document.getElementById("root")!).render(<App />);
