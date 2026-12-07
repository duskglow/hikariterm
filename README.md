# HikariTerm

A Windows-first terminal (also builds on Linux) with local shells, SSH, SFTP
upload, an AI "select and ask" assistant, and a permission-gated MCP server so
Claude can help debug terminal sessions.

Built with Tauri 2 (Rust backend), React + Fluent UI, and xterm.js.

## Status

Milestones 1 to 7 are in place:

- Tabbed local shells through ConPTY. PowerShell 7, Windows PowerShell, cmd,
  Git Bash and WSL distros are detected automatically, and custom shell
  profiles can be added.
- Split panes in any arrangement, with draggable dividers and keyboard focus
  movement.
- A saved-session tree with folders in the sidebar.
- Layered terminal settings: built-in defaults, then global, then each folder
  from the top down, then the session. Every field shows where its value comes
  from and can be reset.
- Fonts (installed monospace fonts are listed), cursor, scrollback, bell,
  copy-on-select, right-click behavior, padding and contrast settings.
- Nine built-in color schemes, plus import from Windows Terminal JSON and
  iTerm2 `.itermcolors` files.
- SSH sessions, saved or through the quick-connect box (`user@host:port`):
  - Sign-in tries the session's key, then keys in the Windows OpenSSH agent or
    Pageant, then a saved password, then keyboard-interactive (including
    two-step codes), then asks for a password.
  - Host keys are checked against HikariTerm's known_hosts and your OpenSSH
    `~/.ssh/known_hosts` (read only). Unknown hosts ask before connecting; a
    changed key shows a strong warning and requires explicit confirmation.
  - Jump hosts (like ProxyJump), chained through other saved sessions.
  - Keepalives, custom TERM, and "press Enter to reconnect" after a session ends.
- An SSH key manager: generate Ed25519, ECDSA or RSA keys (optionally with a
  passphrase), import OpenSSH, PEM or PuTTY `.ppk` keys by copy or link them
  in place, copy the public key, and install it on a server's
  `authorized_keys` in one click.
- Passwords and key passphrases are saved only in Windows Credential Manager
  (Secret Service on Linux), and only when you ask.
- File transfer over SFTP on the same SSH connection (no second sign-in):
  - Drop files or folders from Explorer onto an SSH terminal to upload them
    into the shell's current folder (see below), or onto the Files panel to
    upload into the folder it shows. Dropping onto a local terminal types the
    quoted paths instead.
  - Files panel (Ctrl+Shift+E): browse the server, go to the terminal's
    folder, create folders, rename, delete (with confirmation), upload files
    or folders, and download selections. Double-click a file to download it.
  - Transfers panel: progress, speed, cancel, and "show in folder" for
    downloads. Two transfers run at a time per session; the rest queue.
  - Name clashes ask once per drop: Replace, Keep both ("name (1).ext"), Skip
    existing, or Cancel. Folders are merged and copied recursively.
  - Downloads are written to a `.part` file and renamed when complete;
    cancelled uploads and downloads leave no partial files.

- An AI assistant for terminal output:
  - Select text and press Ctrl+Shift+A (or click the "Ask AI" chip): the
    selection and recent output from the same terminal open in the Assistant
    panel with quick questions ("What does this mean?", "How do I fix this?",
    "Explain this command", "Summarize output", plus your own). Follow-up
    questions keep the conversation.
  - Providers: Claude (Anthropic API), any OpenAI-compatible server (OpenAI,
    LM Studio, llama.cpp, vLLM, OpenRouter, Ollama's /v1), and Ollama's own
    API for local models. Pick a default, override it per saved session or
    per question. API keys live in Windows Credential Manager.
  - Claude requests use `claude-opus-5-5` by default with adaptive thinking
    and an adjustable effort level, and turn on server-side refusal fallback
    for models that support it, so a declined answer is retried on another
    model.
  - Before text leaves the computer, likely secrets (passwords, tokens, API
    keys, private keys, credentials in URLs) are masked; the panel shows how
    many and whether the provider is local or in the cloud.
  - Commands in answers have Copy and Insert. Insert pastes into the terminal
    the question came from and never presses Enter; several lines in a shell
    without bracketed paste ask first.
- **MCP server** (Settings › Claude & MCP) lets Claude Code, Claude Desktop
  or any MCP client look at sessions to help debug:
  - Tools: `list_sessions`, `read_session`, `search_session`,
    `wait_for_output` and `send_input`.
  - A new client must be allowed before it sees anything. Each session it
    wants to read asks "*client* would like to read *session*" with Allow
    once, Allow for N minutes, or Deny.
  - Typing is off by default. Turning it on shows a warning; each input then
    shows the exact text (and whether Enter is pressed) for approval, unless
    you allow typing for a few minutes.
  - Panes a client can read get a blue outline and badge; panes it can type
    into get a red one. Badges have a revoke button, and the status bar has
    "Revoke all access".
  - Likely secrets are masked in what clients receive (on by default).
  - Every request and decision is appended to `mcp-audit.jsonl` in the
    settings folder and listed in Settings. No tool can change settings or
    the log.
  - Transports: a local endpoint only your account can open (named pipe
    `\\.\pipe\hikariterm-mcp-<user>` on Windows, a 0600 Unix socket on
    Linux), reached through the `hikariterm-mcp` stdio bridge; and optional
    streamable HTTP on 127.0.0.1 with a bearer token and a localhost-only
    Host/Origin check (off by default).

### Connecting Claude Code

The installers put the bridge next to the app. In a dev build, build it with
`cargo build -p hikariterm-mcp` first. Then:

```bash
claude mcp add hikariterm -- "C:\path\to\hikariterm-mcp.exe"
```

Settings › Claude & MCP shows the exact command with the right path, the
Claude Desktop config snippet, and the HTTP command with its token.

### Checking an AI provider from the command line

```bash
cargo run -p hikari-llm --example ask -- ollama llama3.1:8b "What does EADDRINUSE mean?"
HIKARI_API_KEY=sk-ant-... cargo run -p hikari-llm --example ask -- anthropic claude-opus-5-5 "What does EADDRINUSE mean?"
```

### Uploading into the shell's current folder

HikariTerm follows the remote shell's folder when the shell reports it with
the standard OSC 7 sequence (many distributions do this already for GNOME
Terminal). Without it, drops go to the folder shown in the Files panel, or to
your home folder. To turn it on, add this to the server's shell startup file:

```bash
# ~/.bashrc
PROMPT_COMMAND='printf "\033]7;file://%s%s\007" "$HOSTNAME" "$PWD"'${PROMPT_COMMAND:+;$PROMPT_COMMAND}
```

```bash
# ~/.zshrc
chpwd() { printf '\033]7;file://%s%s\007' "$HOST" "$PWD"; }; chpwd
```

## Prerequisites

- Rust (stable, MSVC toolchain on Windows) via https://rustup.rs
- Visual Studio 2022 Build Tools with "Desktop development with C++"
- Node.js LTS and pnpm (`npm install -g pnpm`)
- Linux only: `libwebkit2gtk-4.1-dev build-essential libssl-dev libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev pkg-config`

Installers, the updater, CI, code signing and cutting a release are covered in
[docs/RELEASING.md](docs/RELEASING.md).

## Commands

```bash
pnpm install          # once
pnpm dev              # run the app with hot reload
pnpm build            # build installers (with the MCP bridge) into target/release/bundle/
pnpm set-version 0.2.0  # set the version in every manifest
pnpm test             # Rust and UI tests
```

### Trying SSH without a server

A small development SSH server is included. It serves real local shells and
needs nothing installed:

```bash
cargo run -p hikari-ssh --example dev_server
```

Then quick-connect to `test@127.0.0.1:2222` (password `test`), or
`mfa@127.0.0.1:2222` for a two-step keyboard-interactive sign-in (password
`test`, code `123456`). "Install on server" works against it too (it runs the
command in Git Bash with a throwaway home folder), and it serves SFTP from a
`files` folder with a few sample files. It listens on localhost only and is
for development.

The SSH crate's tests run a similar server in-process, so `cargo test` covers
host key trust, every sign-in method, the terminal channel, jump hosts, and
SFTP browsing, transfers, name clashes and cancellation.

## Settings files

Settings are saved automatically to `%APPDATA%\hikariterm` on Windows and
`~/.config/hikariterm` on Linux:

- `config.toml`: general options, global terminal settings, custom shell
  profiles, imported color schemes, and the SSH key list (public parts only).
- `sessions.toml`: saved sessions and folders, each with its own terminal
  overrides.
- `known_hosts`: host keys you trusted in HikariTerm (OpenSSH format).
- `keys/`: private keys HikariTerm generated or copied in.
- `mcp-audit.jsonl`: every MCP request and your decision, one JSON object per line.

Only overridden values are written. A file that fails to parse is renamed to
`*.bak-<time>` and defaults are used, so a bad hand edit never stops the app
from starting. Passwords and passphrases are never stored in these files; they
go to the OS credential store, and only when you ask.

## Layout

| Path | Purpose |
|---|---|
| `crates/hikari-core` | `Transport` trait, session manager, plain-text scrollback, UTF-8 decoding |
| `crates/hikari-pty` | Local shells via ConPTY / Unix PTY, shell detection |
| `crates/hikari-config` | Settings model and TOML storage |
| `crates/hikari-ssh` | SSH connect and sign-in, host keys, key manager, keyring secrets, SSH terminal transport, SFTP |
| `crates/hikari-llm` | AI providers (Claude over raw HTTP, OpenAI-compatible, Ollama), streaming, secret masking |
| `crates/hikari-mcp` | MCP server (tools, local pipe/socket endpoint, token-protected HTTP) over a `Backend` trait |
| `crates/hikariterm-mcp` | Stdio bridge MCP clients launch to reach the running app |
| `src-tauri` | Tauri app: commands and event channels to the UI |
| `ui/src/config` | Settings types, layered resolution, color schemes, settings store |
| `ui/src/panes.ts`, `ui/src/workspace.ts` | Split-pane layout tree and tab/pane state |
| `ui/src/components` | Sidebar, settings page, dialogs, pane area |
| `scripts` | Build helpers: bridge sidecar, release config, version bump |
| `.github/workflows` | CI tests and release builds |

[CLAUDE.md](CLAUDE.md) has more detail for contributors (and coding agents): the project's
hard rules, conventions and known pitfalls.

## Keyboard shortcuts

| Keys | Action |
|---|---|
| Ctrl+Shift+T | New tab (same shell as the current pane) |
| Ctrl+Shift+W | Close pane (closes the tab with its last pane) |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Alt+Shift+D | Split the pane along its longer side |
| Alt+Shift+= / Alt+Shift+- | Split right / split down |
| Alt+Arrow keys | Move focus between panes |
| Ctrl+Shift+C / Ctrl+Shift+V | Copy / paste |
| Ctrl+Shift+B | Show or hide the sidebar |
| Ctrl+Shift+E | Show or hide the Files panel (SSH sessions) |
| Ctrl+Shift+A | Ask the AI assistant about the selection (or open it) |
| Ctrl+, | Settings |
| Right-click | Copy the selection, or paste (configurable) |
| Middle-click a tab | Close it |

## Milestones

1. Skeleton: local shells in tabs ✅
2. Layered config (global, folder, session), settings UI, session tree, themes and fonts, split panes ✅
3. SSH: all auth methods, known_hosts, key manager, OS keyring ✅ (port forwarding moves to a later milestone)
4. SFTP upload and download, drag and drop, transfers panel ✅
5. AI assistant: Anthropic, OpenAI-compatible and Ollama providers ✅
6. MCP server with permission prompts, audit log, stdio bridge and HTTP mode ✅
7. Packaging: installers, updater, CI for Windows and Linux, code-signing hooks ✅
8. Serial, X11 forwarding and SSH port forwarding

## Contributing

Bug reports and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md), the
[AI use policy](AI_POLICY.md) and the [Code of Conduct](CODE_OF_CONDUCT.md). Report
security problems privately, as described in [SECURITY.md](SECURITY.md).

## License

HikariTerm is licensed under the [Apache License 2.0](LICENSE).
