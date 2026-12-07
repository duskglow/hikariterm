# Contributing

Thanks for helping. HikariTerm is in alpha: it works for daily use, but expect rough edges,
and expect some settings and file formats to change before 1.0.

## Project status

HikariTerm is developed by one maintainer, who reviews pull requests and answers issues.
Bug fixes with tests are the most likely to be merged. For new features, open an issue first
to check that it fits before you build it. The open items in [CLAUDE.md](CLAUDE.md) are good
starting points.

## Setup

You need Rust (stable; the MSVC toolchain on Windows), Node.js LTS and pnpm. On Windows you
also need the Visual Studio 2022 Build Tools with "Desktop development with C++". The
[README](README.md#prerequisites) lists the Linux packages.

```bash
pnpm install
pnpm dev                                   # run the app with hot reload
pnpm test                                  # Rust and UI tests
cargo fmt --all                            # Rust formatting, checked by CI
pnpm --dir ui exec prettier --write src    # UI formatting, checked by CI
cargo run -p hikari-ssh --example dev_server   # local SSH/SFTP server for testing
```

CI runs the tests on Windows and Ubuntu. A change has to build and pass on both.

## Conduct

Be professional, keep discussions technical, and keep politics out of the project entirely.
See [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

## Using AI tools

AI-assisted contributions are welcome. You remain responsible for everything you submit:
test it, review it, and keep commit messages factual. See [AI_POLICY.md](AI_POLICY.md).

## Ground rules

A terminal holds people's shells, servers and credentials, so these rules come before
convenience:

* **Consent gates stay closed by default.** Every way into a session from outside goes
  through the permission broker: MCP clients, the AI assistant, anything new. Nothing may
  read a session, or type into one, without the user's approval. No tool or setting
  reachable through MCP may change settings, permissions or the audit log.
* **Nothing runs on its own.** Text that comes from an AI answer or an MCP client is never
  followed by Enter unless the user approved that exact input.
* **Secrets stay in the OS credential store.** Passwords, passphrases, API keys and tokens
  never go into the TOML files, logs, the audit log or error messages. Secret masking for
  cloud AI providers and MCP clients stays on by default; only the user turns it off.
* **The user's own files are read-only.** HikariTerm reads `~/.ssh/known_hosts` and keys the
  user links, and never writes, moves or deletes anything in `~/.ssh` or other files it
  didn't create. Its own data lives in its settings folder.
* **Host keys are always checked.** No option to skip verification, and a changed key always
  needs explicit confirmation.
* **Windows and Linux both work.** Platform-specific code goes behind `cfg` (Rust) or a
  runtime check (UI), with the other platform handled.
* Add tests for what you change. The SSH crate has an in-process test server, so SSH and
  SFTP changes can be tested without a real host.

## Reporting a bug

Please include:
* the HikariTerm version (Settings › About & updates) and your OS;
* the shell, or the SSH server and its OS, if the problem involves one;
* steps to reproduce, and what you expected instead.

Check anything you paste for passwords, tokens, host names and private paths first.
Terminal output and `mcp-audit.jsonl` can contain them.

Security problems don't go in public issues. See [SECURITY.md](SECURITY.md).

## License

By contributing, you agree that your contributions are licensed under the
[Apache License 2.0](LICENSE), like the rest of the project.
