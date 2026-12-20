// Writes the extra Tauri config used for release builds in CI, turning on the
// parts that need secrets or repository settings when they are present:
//
//   UPDATER_PUBKEY          public key from `pnpm tauri signer generate`; turns on
//                           the updater and signed update artifacts
//   UPDATER_ENDPOINT        where latest.json lives (default: this repository's
//                           latest GitHub release)
//   GITHUB_REPOSITORY       owner/name, set by GitHub Actions
//   WINDOWS_CERTIFICATE_THUMBPRINT
//                           a code-signing certificate already in the Windows
//                           certificate store (the release workflow imports it)
//   WINDOWS_TIMESTAMP_URL   timestamp server for that certificate
//   WINDOWS_SIGN_COMMAND    a custom signing command instead (for example Azure
//                           Trusted Signing); %1 is the file to sign
//   REQUIRE_UPDATER         "true" for tagged releases: fail instead of building
//                           without the updater
//   HAS_UPDATER_PRIVATE_KEY "true" when the signing secrets are set (the secrets
//                           themselves never reach this script)
//
// Usage: node scripts/ci-config.mjs <output.json>
import { writeFileSync } from "node:fs";

const env = (name) => (process.env[name] ?? "").trim();
const out = process.argv[2];
if (!out) {
  console.error("usage: node scripts/ci-config.mjs <output.json>");
  process.exit(2);
}

const config = { bundle: { windows: {} }, plugins: {} };
const notes = [];

const pubkey = env("UPDATER_PUBKEY");
if (env("REQUIRE_UPDATER") === "true") {
  // A release without the updater would leave everyone who installs it unable
  // to auto-update, so refuse rather than build one by accident.
  const missing = [];
  if (!pubkey) missing.push("the UPDATER_PUBKEY variable");
  if (env("HAS_UPDATER_PRIVATE_KEY") !== "true") {
    missing.push("the TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD secrets");
  }
  if (missing.length) {
    console.error(`Release builds need ${missing.join(" and ")} (see docs/RELEASING.md).`);
    process.exit(1);
  }
}
if (pubkey) {
  const repo = env("GITHUB_REPOSITORY");
  const endpoint =
    env("UPDATER_ENDPOINT") || (repo && `https://github.com/${repo}/releases/latest/download/latest.json`);
  if (!endpoint) {
    console.error("UPDATER_PUBKEY is set but there is no UPDATER_ENDPOINT or GITHUB_REPOSITORY");
    process.exit(1);
  }
  if (!endpoint.startsWith("https://")) {
    console.error(`UPDATER_ENDPOINT must use https:// (got ${endpoint})`);
    process.exit(1);
  }
  config.bundle.createUpdaterArtifacts = true;
  config.plugins.updater = {
    pubkey,
    endpoints: [endpoint],
    windows: { installMode: "passive" },
  };
  notes.push(`updater on (${endpoint})`);
} else {
  notes.push("updater off (no UPDATER_PUBKEY)");
}

const signCommand = env("WINDOWS_SIGN_COMMAND");
const thumbprint = env("WINDOWS_CERTIFICATE_THUMBPRINT");
if (signCommand) {
  config.bundle.windows.signCommand = signCommand;
  notes.push("Windows signing with WINDOWS_SIGN_COMMAND");
} else if (thumbprint) {
  config.bundle.windows.certificateThumbprint = thumbprint;
  config.bundle.windows.digestAlgorithm = "sha256";
  config.bundle.windows.timestampUrl = env("WINDOWS_TIMESTAMP_URL") || "https://timestamp.digicert.com";
  notes.push("Windows signing with the imported certificate");
} else {
  notes.push("Windows binaries unsigned");
}

writeFileSync(out, JSON.stringify(config, null, 2) + "\n");
console.log(`ci-config: ${notes.join("; ")}`);
