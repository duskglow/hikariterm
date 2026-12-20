// Builds the hikariterm-mcp bridge and puts it where Tauri's `externalBin`
// expects it: src-tauri/binaries/hikariterm-mcp-<target triple>[.exe].
// Runs as part of `beforeBuildCommand` in src-tauri/release.conf.json, so the
// installers ship the bridge next to the app.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

// The Tauri CLI tells before-commands which target it is building for.
let triple = process.env.TAURI_ENV_TARGET_TRIPLE;
if (!triple) {
  const info = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  triple = info.match(/^host: (\S+)/m)[1];
}
const debug = process.env.TAURI_ENV_DEBUG === "true";
const exe = triple.includes("windows") ? ".exe" : "";

const args = ["build", "-p", "hikariterm-mcp", "--target", triple];
if (!debug) args.push("--release");
console.log(`sidecar: cargo ${args.join(" ")}`);
execFileSync("cargo", args, { cwd: root, stdio: "inherit" });

const targetDir = process.env.CARGO_TARGET_DIR || join(root, "target");
const from = join(targetDir, triple, debug ? "debug" : "release", `hikariterm-mcp${exe}`);
const to = join(root, "src-tauri", "binaries", `hikariterm-mcp-${triple}${exe}`);
mkdirSync(dirname(to), { recursive: true });
copyFileSync(from, to);
console.log(`sidecar: ${to}`);
