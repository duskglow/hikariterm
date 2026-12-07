# CLAUDE.md

Guidance for Claude Code (and humans) working on **HikariTerm**, a Windows-first terminal
(also built for Linux) with local shells, SSH and SFTP, an AI "select and ask" assistant, and
a permission-gated MCP server that lets Claude look at terminal sessions. Tauri 2 with a Rust
backend; React, Fluent UI v9 and xterm.js in the UI.

## Non-negotiable rules

1. **Consent gates stay closed by default.**
   * Every outside access to a session (MCP clients today, anything new later) goes through
     the permission broker in `src-tauri/src/mcp.rs`. Reading needs an approval; typing is
     off by default and each input needs its own approval unless the user allowed typing
     for a time.
   * No MCP tool may change settings, permissions or the audit log. Every request and
     decision is appended to `mcp-audit.jsonl`.
   * Text from an AI answer or an MCP client is never followed by Enter without the user's
     approval of that exact input. The assistant's Insert pastes and stops.
2. **Secrets never touch disk in plain text.** Passwords, passphrases, API keys and the MCP
   HTTP token live in the OS credential store (`keyring` crate), saved only when the user
   asks. Never put them in the TOML files, logs, the audit log or error messages. Secret
   masking for AI providers and MCP clients stays on by default.
3. **The user's own files are read-only.** Read `~/.ssh/known_hosts` and keys the user links
   in place; never write, move or delete anything in `~/.ssh`. HikariTerm writes only to its
   settings folder (`%APPDATA%\hikariterm`, `~/.config/hikariterm`), and deletes only keys
   it generated or copied into `keys/` (`managed`).
4. **Host keys are always checked**, against HikariTerm's `known_hosts` and the user's
   OpenSSH one. No skip option; a changed key needs explicit confirmation.
5. **Both platforms build and pass.** CI runs on Windows and Ubuntu. Keep platform code
   behind `cfg` (Rust) or a runtime check (UI) with the other platform handled.
6. **Privacy while testing.** Terminal content can hold someone's credentials. Use the dev
   SSH server and throwaway data; don't print the contents of the user's real sessions,
   settings or audit log unless they ask.

## Layout

The README's [Layout](README.md#layout) table lists every crate and UI folder. In short:

```
crates/hikari-core     Transport trait, SessionManager, plain-text scrollback, UTF-8 decoding
crates/hikari-pty      local shells (ConPTY / Unix PTY), shell detection
crates/hikari-config   settings model (serde) and TOML storage with .bak recovery
crates/hikari-ssh      russh connect/auth, known_hosts, key manager, keyring, SSH transport, SFTP
                       examples/dev_server.rs: local SSH+SFTP server for manual testing
crates/hikari-llm      providers (Claude over raw HTTP, OpenAI-compatible, Ollama), streaming, masking
crates/hikari-mcp      MCP server: tools, pipe/socket endpoint, token HTTP, over a Backend trait
crates/hikariterm-mcp  stdio bridge that MCP clients launch; shipped next to the app
src-tauri/src          commands.rs (sessions), ssh.rs (connect, prompts), sftp.rs, ai.rs,
                       mcp.rs (broker, audit), settings.rs, lib.rs (setup, plugins, updater)
ui/src                 App.tsx (tabs, shortcuts, drag and drop), TerminalView.tsx (one xterm pane),
                       workspace.ts + panes.ts (tab/split state), terminals.ts (pane registry),
                       config/ (types, layered resolution, schemes, store), components/,
                       mcp.tsx, transfers.tsx, updates.tsx
scripts/               sidecar.mjs (builds the bridge for the bundle), ci-config.mjs, set-version.mjs
docs/RELEASING.md      installers, updater keys, signing, cutting a release
```

## Commands

```bash
pnpm install
pnpm dev                                        # app with hot reload
pnpm test                                       # cargo test --workspace + vitest
pnpm --dir ui exec prettier --check src         # UI formatting (CI fails on it)
pnpm --dir ui exec tsc --noEmit -p .            # UI type check
cargo run -p hikari-ssh --example dev_server    # SSH/SFTP on 127.0.0.1:2222: test/test, mfa/test+123456
cargo run -p hikari-llm --example ask -- ollama <model> "question"
pnpm build                                      # release installers into target/release/bundle
pnpm set-version X.Y.Z                          # Cargo.toml, tauri.conf.json, ui/package.json
```

Rust isn't rustfmt-formatted yet, and CI doesn't check it. Match the surrounding style and
don't reformat files you aren't otherwise changing.

To drive the real app window (screenshots, typing, clicking), start it with
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9223` and talk CDP to
`http://127.0.0.1:9223/json`. Opening `localhost:1420` in a normal browser doesn't work:
there is no Tauri backend, so no sessions open.

## Conventions and gotchas

* **Settings types exist twice.** The Rust model in `hikari-config/src/model.rs` and the
  TypeScript one in `ui/src/config/types.ts` must match (serde names, defaults). Likewise
  `PromptHost.tsx` mirrors `PromptRequest` in `src-tauri/src/ssh.rs`. Only overridden values
  are written to TOML, and a file that fails to parse is renamed to `*.bak-<time>`.
* **Fluent UI's focus manager (Tabster) takes Tab** on the whole window. Terminal panes opt
  out with `data-tabster` (`ignoreKeydown: { Tab: true }`). New areas that need Tab must do
  the same.
* **Dialogs that are unmounted instead of closed don't restore focus.** Put focus back
  yourself (see `PromptHost.tsx`), or the terminal stops receiving keys.
* **`FluentProvider` gets no layout classes.** Fluent copies its `className` onto the portal
  node for menus, tooltips and dialogs; a full-height class there covers the whole window.
  Keep it to `style={{ height: "100%" }}` and lay out an inner div.
* **Pane callbacks:** `TerminalView` creates xterm once per mount and reads props through
  `propsRef`. Restarting a session bumps `generation`, which remounts the view.
* **The MCP bridge is a sidecar only in release builds.** `externalBin` lives in
  `src-tauri/release.conf.json`, merged by `pnpm build`; dev builds don't bundle it
  (`cargo build -p hikariterm-mcp` to test it).
* **The updater is registered only when the build has a public key** (`scripts/ci-config.mjs`
  writes it from CI secrets). Dev builds have no updater, and the UI hides it.
* **Vite and quick multi-step edits:** while `pnpm dev` runs, make each file change in one
  write. Several rapid partial edits can leave Vite serving a stale in-between version.
* Commit messages: imperative subject, a body explaining *why*. Follow
  [AI_POLICY.md](AI_POLICY.md): state only what was actually done and tested, and keep the
  `Co-Authored-By` trailer on AI-assisted commits.

## Status and next steps

**Alpha (0.1.x).** Milestones 1 to 7 are done (see the README): local shells, layered
settings and split panes, SSH with every sign-in method, SFTP, the AI assistant, the MCP
server, and packaging with the updater.

Open items, roughly by value:
1. SSH port forwarding (local and remote), deferred from the SSH milestone.
2. A serial-port transport (a new `Transport` implementation plus a connection form).
3. X11 forwarding over SSH.
4. Code signing for the Windows installers (the hooks exist; there is no certificate yet).
5. Bring the Rust code under `cargo fmt` (one formatting-only commit) and add the check to CI.
