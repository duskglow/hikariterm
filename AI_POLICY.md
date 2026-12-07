# AI use policy

## How this project was made

HikariTerm was written with [Claude Code](https://claude.com/claude-code), using Anthropic's
Claude Opus 5.5 model, under the direction of a human maintainer. The maintainer:

* set the goals;
* made the design decisions;
* tested the app, and uses it daily;
* reviewed the results.

Commits co-written with AI carry a `Co-Authored-By` trailer that says so.

## AI-assisted contributions are welcome

You may use AI tools to write code, tests or documentation for HikariTerm. We care about the
quality of a contribution, not about which tools produced it.

## Your contribution is your responsibility

* **You are the author.** Whatever you submit, you are accountable for it: its correctness,
  its licensing, and its consequences. "The AI wrote it" is not an explanation for a bug, a
  hallucinated API, or a broken test. Low-quality contributions will be treated as
  low-quality contributions, whatever tool produced them.
* **Test it and review it yourself before you submit it.** Run the test suite. Run the app
  and use the change for real, on Windows or Linux, against an SSH server where that makes
  sense (`cargo run -p hikari-ssh --example dev_server` gives you one). Read every line. If
  you cannot explain what a change does and why it is correct, it is not ready.
* **Check the facts.** Anything that depends on how something else behaves must be checked
  against the real source: terminal escape sequences (xterm's documentation), the SSH and
  SFTP specifications, the MCP specification, the Tauri, xterm.js and Fluent UI APIs, and
  the APIs of the AI providers. Do not trust a model's description alone. Code built on
  invented behaviour fails in front of users, and in a terminal it can fail in ways that
  leak credentials or run the wrong command.

## Commit messages and pull requests

* **Descriptive and to the point.** Say what changed and why. Skip the boilerplate,
  filler and marketing tone.
* **Free of hallucinations.** Describe only what the change actually does, how you actually
  tested it, and what you actually observed. Do not claim tests pass that you did not run,
  cite issues that do not exist, or describe behaviour you did not verify.
* **Disclose substantial AI help.** Add a trailer such as
  `Co-Authored-By: <model or tool>` or `Assisted-by: <tool>` to the commit message. It is not
  a penalty. It helps reviewers know where to look harder.

## This project's own rules still apply

AI assistance changes nothing in [CONTRIBUTING.md](CONTRIBUTING.md). In particular:

* consent gates stay closed by default, and nothing types into a session unapproved;
* secrets stay in the OS credential store;
* the user's own files, such as `~/.ssh`, are read-only;
* **never paste real terminal output, credentials, private keys, host names or audit logs
  into an AI service** that you do not control while working on HikariTerm. They may be
  someone else's, and they are easy to leak by accident.

Maintainers may ask how a change was produced and tested. They may decline contributions
that show signs of unreviewed generation, such as code that does not match its description,
tests that do not test anything, or confidently wrong explanations.
