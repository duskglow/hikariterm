# Building and releasing HikariTerm

## Installers on your own machine

```bash
pnpm install
pnpm build
```

`pnpm build` runs `tauri build` with `src-tauri/release.conf.json`. That
config builds the `hikariterm-mcp` bridge first (`scripts/sidecar.mjs`) and
ships it next to the app, so the `claude mcp add` command in Settings works
straight after installing.

Output lands in `target/release/bundle/`:

| OS | Files |
|---|---|
| Windows | `nsis/HikariTerm_<version>_x64-setup.exe` (per user, no admin), `msi/HikariTerm_<version>_x64_en-US.msi` (per machine) |
| Linux | `deb/…amd64.deb`, `rpm/…x86_64.rpm`, `appimage/…amd64.AppImage` |

Each OS builds its own installers. Building Windows installers on Linux (or
the reverse) isn't set up; use CI for the other platform.

Local builds have no updater and aren't code-signed unless you pass the extra
config described below.

## Packaging for a Linux distribution

A distribution's packages should be updated by its package manager, not by
HikariTerm replacing its own files behind `dpkg` or `rpm`. Build them without
the updater:

```bash
HIKARITERM_PACKAGED_BY="Example Linux" pnpm build:distro --bundles deb
```

- `build:distro` is `pnpm build` with `--no-default-features`, which turns off
  the `self-update` Cargo feature in `src-tauri/Cargo.toml`. The updater plugin
  isn't compiled, and its permissions (`src-tauri/capabilities/self-update/`)
  aren't granted, so no updater config can turn it back on.
- The About page of such a build says "Updating is managed externally."
  `HIKARITERM_PACKAGED_BY` is optional; when set, it adds "Packaged by" and
  that name.
- `--bundles` picks the formats: `deb`, `rpm` or both. The `.deb` installs the
  app as `/usr/bin/hikariterm` and the MCP bridge as `/usr/bin/hikariterm-mcp`,
  next to each other, which is where the app looks for the bridge.
- If you build the binaries yourself instead of with `tauri build`, pass
  `--no-default-features` to `cargo build -p hikariterm --release`, build the
  bridge with `cargo build -p hikariterm-mcp --release`, and install both into
  the same folder.
- The build needs network access for `pnpm install` and Cargo's downloads
  unless you prepare those ahead (`cargo vendor`, a pnpm store).

## Releasing with GitHub Actions

Two workflows live in `.github/workflows/`:

- **CI** (`ci.yml`) runs on pushes to `main` and on pull requests, on Windows
  and Ubuntu 22.04. It checks UI formatting, builds the UI and runs the UI
  and Rust tests.
- **Release** (`release.yml`) runs when you push a `v*` tag. It builds the
  installers on both systems and attaches them to a **draft** GitHub release,
  together with `latest.json` for the updater. Review the draft and publish
  it. Running the workflow by hand without a tag uploads the installers as
  workflow artifacts and makes no release.

To cut a release:

1. Move the entries under `## [Unreleased]` in `CHANGELOG.md` into a new
   `## [0.2.0]` section, and update the matching heading in
   `website/index.html`. The release workflow copies that `CHANGELOG.md`
   section into both the draft GitHub release and `latest.json` (which is shown
   in **Settings › About & updates**).
2. Bump the version, tag, and push:

```bash
pnpm set-version 0.2.0
git commit -am "Release 0.2.0"
git tag v0.2.0
git push origin main v0.2.0
```

The release job fails early if the tag doesn't match the version in
`src-tauri/tauri.conf.json`.

## The updater

Installed copies check for updates when they start (users can turn this off
in Settings › About & updates) and can install an update and restart from
there. Updates are verified against a public key built into the app, so only
installers signed with your private key are accepted.

The updater is turned on only for release builds made with these settings
(in the GitHub repository's **Settings › Secrets and variables › Actions**):

| Name | Kind | Value |
|---|---|---|
| `UPDATER_PUBKEY` | Variable | Contents of the `.pub` file below |
| `TAURI_SIGNING_PRIVATE_KEY` | Secret | Contents of the private key file below |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Secret | Its password |
| `UPDATER_ENDPOINT` | Variable, optional | Where `latest.json` is served. Defaults to `https://github.com/<owner>/<repo>/releases/latest/download/latest.json` |

Make the key pair once, on your own machine:

```bash
pnpm tauri signer generate -w ~/.tauri/hikariterm.key
```

Keep the private key and its password in two places, such as a password manager
and an offline copy. The GitHub secret is not a backup: GitHub never shows it
again. If you lose the key, existing installs can't be updated to builds signed
with a new key; users would have to download a new installer by hand.

A tagged release fails at "Write release config" if the public key variable or
either signing secret is missing, so a release can't ship without its updater by
accident. A manual run (workflow_dispatch) without them still builds, with no
updater, for testing.

To change keys later, ship one release signed with the old key that carries the
new public key, then sign everything after it with the new key.

Notes:

- `latest.json` lists the NSIS and MSI installers separately; the updater
  looks for the entry matching how HikariTerm was installed and otherwise
  uses the NSIS installer.
- Because the default endpoint is the *latest* GitHub release, a draft or
  pre-release isn't offered to users until you publish it as the latest
  release.

## Code signing

Unsigned Windows installers work, but SmartScreen warns users when they run
them. The release workflow can sign every executable and installer in one of
two ways.

**A certificate file (`.pfx`).** Add these secrets:

| Name | Value |
|---|---|
| `WINDOWS_CERTIFICATE` | The `.pfx` file, base64-encoded (`[Convert]::ToBase64String([IO.File]::ReadAllBytes("cert.pfx"))` in PowerShell) |
| `WINDOWS_CERTIFICATE_PASSWORD` | The `.pfx` password |
| `WINDOWS_TIMESTAMP_URL` (variable, optional) | Timestamp server; defaults to `http://timestamp.digicert.com` |

The workflow imports the certificate into the runner's certificate store and
Tauri signs with `signtool`.

**A signing command.** For cloud signing (for example Azure Trusted Signing,
or a key kept in a hardware module), set the `WINDOWS_SIGN_COMMAND` variable
to the command to run for each file, with `%1` where the file path goes, for
example:

```text
trusted-signing-cli -e https://eus.codesigning.azure.net -a MyAccount -c MyProfile %1
```

Install the tool and provide its credentials in an extra workflow step before
the build. When `WINDOWS_SIGN_COMMAND` is set it wins over the certificate.

Linux packages aren't signed. The updater signature (above) still protects
updates installed through the app.

`scripts/ci-config.mjs` turns these settings into the extra Tauri config the
release build uses, and prints which ones are on.

## Version numbers

The version lives in four places, which `pnpm set-version` keeps in step:
`Cargo.toml` (`[workspace.package]`), `src-tauri/tauri.conf.json`,
`ui/package.json`, and the version badge in `website/index.html`. The MSI installer only accepts versions of the form
`major.minor.patch` with numbers, so avoid `-beta` suffixes on Windows
releases.
