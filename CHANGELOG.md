# Changelog

All notable changes to HikariTerm are documented here. The release workflow
copies the matching version section into both the GitHub release and
`latest.json` so users can read release notes in **Settings › About & updates**.

## [Unreleased]

## [0.2.0] - 2026-12-20

### Added
- Display release notes from `latest.json` below the **Check for updates** button in **Settings › About & updates**.
- Populate `latest.json` and GitHub releases from `CHANGELOG.md` automatically in CI.
- Built-in HikariTerm guide for the AI assistant and distro builds without the self-updater (`--no-default-features`).
- Tab strip overflow scrolling for reaching tabs that don't fit on screen.

### Security & Fixes
- **SSH & SFTP**: hardened SFTP entry-name validation, canonical download containment, symlink/reparse-point skipping, atomic temp-file downloads and remote overwrites, full OpenSSH `known_hosts` parsing (`@revoked`, `@cert-authority`, hashed hosts, algorithm mismatch detection), restrictive SSH key permissions, SFTP-first public-key installation, and removal of legacy AES-CBC ciphers.
- **MCP**: scoped Windows named pipes by user SID with SDDL and client owner verification, scoped Unix sockets to `0700` per-UID directories with `peer_cred` checks, enforced 32+ character constant-time HTTP tokens with strict `Host`/`Origin` checks, redacted full scrollback before slicing/searching, serialized per-connection permission prompts with revocation epochs, and hardened the audit log.
- **AI assistant**: fixed local-host detection, required `https://` by default for non-loopback providers with an explicit per-provider **Allow unencrypted HTTP** opt-in (for LAN servers such as `llama.cpp` without TLS), disabled redirects, expanded single-pass secret redaction across user and assistant messages, and bounded response/stream buffers.
- **Terminal & UI**: sanitized pasted input and shell-quoted dropped paths, validated OSC 7 paths and external URLs, hardened Markdown parsing, bounded scrollback/UTF-8 flushing, fixed PTY and session shutdown races, and tightened Tauri CSP and capabilities.

## [0.1.0]

### Added
- Initial release of HikariTerm for Windows and Linux: local shells, SSH/SFTP with jump hosts and key management, AI terminal assistant with secret redaction, and a permission-gated MCP server.
