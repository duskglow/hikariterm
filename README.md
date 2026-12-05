# HikariTerm

A Windows-first terminal (also builds on Linux) with local shells, SSH, SFTP
upload, an AI "select and ask" assistant, and a permission-gated MCP server so
Claude can help debug terminal sessions.

Built with Tauri 2 (Rust backend), React + Fluent UI, and xterm.js.

## Status

Milestone 1 (skeleton) is in place: tabbed local shells through ConPTY, with
shells detected automatically (PowerShell 7, Windows PowerShell, cmd, Git Bash,
WSL distros). SSH, settings, SFTP, the AI assistant and MCP follow; see the
milestones below.

## Prerequisites

- Rust (stable, MSVC toolchain on Windows) via https://rustup.rs
- Visual Studio 2022 Build Tools with "Desktop development with C++"
- Node.js LTS and pnpm (`npm install -g pnpm`)
- Linux only: `libwebkit2gtk-4.1-dev build-essential libssl-dev libayatana-appindicator3-dev librsvg2-dev`

## Commands

```bash
pnpm install          # once
pnpm dev              # run the app with hot reload
pnpm build            # build installers into target/release/bundle/
cargo test --workspace
```

## Layout

| Path | Purpose |
|---|---|
| `crates/hikari-core` | `Transport` trait, session manager, plain-text scrollback, UTF-8 decoding |
| `crates/hikari-pty` | Local shells via ConPTY / Unix PTY, shell detection |
| `src-tauri` | Tauri app: commands and event channels to the UI |
| `ui` | React + Fluent UI front end with xterm.js |

## Keyboard shortcuts

| Keys | Action |
|---|---|
| Ctrl+Shift+T | New tab (same shell as the current tab) |
| Ctrl+Shift+W | Close tab |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Ctrl+Shift+C / Ctrl+Shift+V | Copy / paste |
| Right-click | Copy the selection, or paste if nothing is selected |
| Middle-click a tab | Close it |

## Milestones

1. Skeleton: local shells in tabs ✅
2. Layered config (global, folder, session), settings UI, session tree, themes and fonts, split panes
3. SSH: all auth methods, known_hosts, key manager, OS keyring
4. SFTP upload and download, drag and drop, transfers panel
5. AI assistant: Anthropic, OpenAI-compatible and Ollama providers
6. MCP server with permission prompts, audit log, stdio bridge and HTTP mode
7. Packaging: installers, updater, CI for Windows and Linux
8. Serial and X11 forwarding
