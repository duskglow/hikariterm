# HikariTerm

A Windows-first terminal (also builds on Linux) with local shells, SSH, SFTP
upload, an AI "select and ask" assistant, and a permission-gated MCP server so
Claude can help debug terminal sessions.

Built with Tauri 2 (Rust backend), React + Fluent UI, and xterm.js.

## Status

Milestones 1 and 2 are in place:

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

SSH, SFTP, the AI assistant and MCP follow; see the milestones below.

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
pnpm test             # Rust and UI tests
```

## Settings files

Settings are saved automatically to `%APPDATA%\hikariterm` on Windows and
`~/.config/hikariterm` on Linux:

- `config.toml`: general options, global terminal settings, custom shell
  profiles, imported color schemes.
- `sessions.toml`: saved sessions and folders, each with its own terminal
  overrides.

Only overridden values are written. A file that fails to parse is renamed to
`*.bak-<time>` and defaults are used, so a bad hand edit never stops the app
from starting. Secrets will never be stored in these files; they go to the OS
keyring.

## Layout

| Path | Purpose |
|---|---|
| `crates/hikari-core` | `Transport` trait, session manager, plain-text scrollback, UTF-8 decoding |
| `crates/hikari-pty` | Local shells via ConPTY / Unix PTY, shell detection |
| `crates/hikari-config` | Settings model and TOML storage |
| `src-tauri` | Tauri app: commands and event channels to the UI |
| `ui/src/config` | Settings types, layered resolution, color schemes, settings store |
| `ui/src/panes.ts`, `ui/src/workspace.ts` | Split-pane layout tree and tab/pane state |
| `ui/src/components` | Sidebar, settings page, dialogs, pane area |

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
| Ctrl+, | Settings |
| Right-click | Copy the selection, or paste (configurable) |
| Middle-click a tab | Close it |

## Milestones

1. Skeleton: local shells in tabs ✅
2. Layered config (global, folder, session), settings UI, session tree, themes and fonts, split panes ✅
3. SSH: all auth methods, known_hosts, key manager, OS keyring
4. SFTP upload and download, drag and drop, transfers panel
5. AI assistant: Anthropic, OpenAI-compatible and Ollama providers
6. MCP server with permission prompts, audit log, stdio bridge and HTTP mode
7. Packaging: installers, updater, CI for Windows and Linux
8. Serial and X11 forwarding
