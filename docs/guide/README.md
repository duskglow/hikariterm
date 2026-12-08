# HikariTerm user guide

1. [Getting started and shells](01-getting-started.md)
2. [Tabs and split panes](02-tabs-and-panes.md)
3. [SSH connections and sign-in](03-ssh.md)
4. [The key manager](04-key-manager.md)
5. [SFTP and the Files panel](05-sftp.md)
6. [Settings, layers and themes](06-settings-and-themes.md)
7. [The AI assistant](07-ai-assistant.md)
8. [MCP and permissions](08-mcp.md)
9. [Keyboard shortcuts](09-keyboard-shortcuts.md)
10. [Updates and installers](10-updates-and-installers.md)

## For contributors

These pages are built into the app (`src-tauri/src/guide.rs`) and the AI assistant answers
"how do I…" questions from them, so keep them accurate to the code and update them with the
features they describe. Each file starts with a `#` title and is split into `##` sections;
local models get only the sections whose headings and text best match the question, so give
sections headings that name the task. A new file must also be added to `FILES` in
`guide.rs` (a test checks this). This index isn't sent to the model.
