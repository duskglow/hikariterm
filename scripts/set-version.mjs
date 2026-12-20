// Sets the app version everywhere it is written down:
// Cargo.toml (workspace), src-tauri/tauri.conf.json and ui/package.json,
// then refreshes Cargo.lock.
//
// Usage: node scripts/set-version.mjs 0.2.0
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const version = process.argv[2];
if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version ?? "")) {
  console.error("usage: node scripts/set-version.mjs <major.minor.patch>");
  process.exit(2);
}

function edit(file, change) {
  const path = join(root, file);
  const before = readFileSync(path, "utf8");
  const after = change(before);
  if (after === before) throw new Error(`${file}: version not found`);
  writeFileSync(path, after);
  console.log(`set-version: ${file}`);
}

// Only the [workspace.package] version, not dependency versions.
edit("Cargo.toml", (s) =>
  s.replace(/(\[workspace\.package\](?:[\s\S]*?)\nversion = )"[^"]*"/, (m, prefix) => {
    // Ensure we didn't cross into another [section] header.
    if (/\n\[/.test(prefix.slice("[workspace.package]".length))) return m;
    return `${prefix}"${version}"`;
  }),
);
edit("src-tauri/tauri.conf.json", (s) => s.replace(/("version": )"[^"]*"/, `$1"${version}"`));
edit("ui/package.json", (s) => s.replace(/("version": )"[^"]*"/, `$1"${version}"`));
edit("website/index.html", (s) => s.replace(/(Alpha · version )[\d.]+(?:-[0-9A-Za-z.-]+)?/, `$1${version}`));

execFileSync("cargo", ["update", "--workspace", "--offline"], { cwd: root, stdio: "inherit" });
console.log(`set-version: now ${version}`);
