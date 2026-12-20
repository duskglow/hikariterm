// Extracts release notes for a version from CHANGELOG.md so the release
// workflow puts real notes into both the GitHub release body and latest.json.
//
// Usage:
//   node scripts/release-notes.mjs [version] [--github-output]
//
// If [version] is omitted (e.g. a manual workflow_dispatch run), falls back to
// the [Unreleased] section, then recent git commits, then a default message.
import { execFileSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { appendFileSync, existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const DEFAULT_BODY = "See the assets below to download and install HikariTerm.";

/**
 * Extracts the markdown body under a `## ...` heading matching `target`
 * (e.g. `## [0.2.0] - 2026-12-20`, `## v0.2.0`, `## 0.2.0`, or `## [Unreleased]`).
 */
export function extractChangelogSection(changelog, target) {
  const escaped = target.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const headingRe = new RegExp(`^##\\s+\\[?v?${escaped}\\]?(?:\\s+-\\s+.*|\\s*)$`, "i");
  const lines = changelog.replace(/\r\n?/g, "\n").split("\n");
  let start = -1;
  for (let i = 0; i < lines.length; i++) {
    if (headingRe.test(lines[i].trim())) {
      start = i + 1;
      break;
    }
  }
  if (start === -1) return "";
  let end = lines.length;
  for (let i = start; i < lines.length; i++) {
    if (/^##\s+/.test(lines[i])) {
      end = i;
      break;
    }
  }
  return lines.slice(start, end).join("\n").trim();
}

function recentCommitsFallback(currentTag) {
  try {
    const tags = execFileSync("git", ["tag", "--sort=-v:refname"], {
      cwd: root,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    })
      .split(/\r?\n/)
      .map((t) => t.trim())
      .filter(Boolean);
    const prev = tags.find((t) => t !== currentTag);
    const range = prev ? `${prev}..HEAD` : "HEAD";
    const log = execFileSync("git", ["log", range, "--no-merges", "--pretty=format:- %s", "-n", "30"], {
      cwd: root,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    }).trim();
    return log;
  } catch {
    return "";
  }
}

export function resolveReleaseNotes(rawVersion) {
  const version = (rawVersion ?? "").trim().replace(/^v/i, "");
  const changelogPath = join(root, "CHANGELOG.md");
  const changelog = existsSync(changelogPath) ? readFileSync(changelogPath, "utf8") : "";

  if (version && changelog) {
    const section = extractChangelogSection(changelog, version);
    if (section) return section;
  }
  if (!version && changelog) {
    const unreleased = extractChangelogSection(changelog, "Unreleased");
    if (unreleased) return unreleased;
  }
  const commits = recentCommitsFallback(rawVersion?.trim() || "");
  return commits || DEFAULT_BODY;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const args = process.argv.slice(2);
  const toGithubOutput = args.includes("--github-output");
  const rawVersion = args.find((a) => !a.startsWith("--")) ?? "";
  const body = resolveReleaseNotes(rawVersion);

  if (toGithubOutput) {
    const outPath = process.env.GITHUB_OUTPUT;
    if (!outPath) {
      console.error("GITHUB_OUTPUT is not set");
      process.exit(2);
    }
    const delim = `HIKARI_NOTES_${randomBytes(8).toString("hex")}`;
    appendFileSync(outPath, `body<<${delim}\n${body}\n${delim}\n`, "utf8");
    console.log(`release-notes: wrote ${body.length} chars to GITHUB_OUTPUT`);
  } else {
    process.stdout.write(body + "\n");
  }
}
