# MCP and permissions

HikariTerm runs an MCP server so Claude Code, Claude Desktop or another MCP client can look at your terminal sessions, for example to help debug a failing command. Nothing is shared until you approve it, and every request is logged.

## Connect a client

1. Open **Settings › Claude & MCP** and check that **Turn on the MCP server** is on (it is by default). The status line shows where it listens. Only your own user account can connect.
2. Under **Connect a client**:
   - **Claude Code**: copy the `claude mcp add hikariterm -- "<path>"` command and run it in a terminal.
   - **Claude Desktop**: copy the JSON snippet into `claude_desktop_config.json`.

Both use the `hikariterm-mcp` bridge that is installed next to HikariTerm. HikariTerm must be running for clients to connect.

### Over HTTP

Clients that can't start a program can use HTTP instead: under **HTTP server**, turn on **Also serve MCP over HTTP** (port 47821 by default). It listens only on `127.0.0.1` and needs the **Access token**; copy the ready-made **Claude Code command**. **New token** cuts off clients using the old one.

## What a client can do

- `list_sessions`: see which sessions are open.
- `read_session`: read recent output (as plain text).
- `search_session`: find lines containing some text.
- `wait_for_output`: wait for text to appear.
- `send_input`: type into a session, pressing Enter only if it asks to.

Clients can't change settings, permissions or the audit log.

## Approvals

- **Connecting**: a new client asks "<client> wants to connect"; choose **Allow** or **Deny**.
- **Reading**: each session asks first. **Allow once**, **Allow for N min**, or **Deny**. Set N in **"Allow for a while" lasts, minutes (reading)** (15 by default).
- **Typing** is off by default. To allow clients to ask, turn on **Let clients ask to type into sessions** (and confirm **Turn on**). Every input then shows the exact text and whether Enter will be pressed; tick **I've read this and want it typed**, then **Type it** or **Allow typing for N min**. **Deny** is the default.
- A request nobody answers is denied after two minutes.
- **Mask likely secrets (keys, tokens, passwords) in text sent to clients** is on by default.

## Seeing and revoking access

- A pane being read has a blue outline (**MCP can read**); one a client may type into has a red outline (**MCP can type**). The **×** on that badge revokes access to that session.
- The **MCP** button in the status bar shows connected clients and has **Revoke all access**.
- **Settings › Claude & MCP › Current access** also has **Revoke all access**. Turning the server off clears all approvals.

## Audit log

Every request and decision is appended to `mcp-audit.jsonl` in the settings folder. **Settings › Claude & MCP › Audit log** shows the newest 200 entries (time, client, request, session, outcome), with **Refresh** and **Open folder**.
