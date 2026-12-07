# Security policy

HikariTerm holds shells, SSH connections and credentials, and it lets AI tools look at
terminal sessions when the user allows it. Please report problems such as:

* **MCP access without consent:** a client reading a session, or typing into one, without
  the matching approval; approvals outliving their time limit or the "Revoke" button; a tool
  that changes settings, permissions or the audit log; or other user accounts reaching the
  named pipe or Unix socket.
* **The HTTP endpoint:** anything reaching it from another machine, or from a web page in a
  browser (DNS rebinding, a missing Origin or Host check), or using it without the token.
* **Leaked secrets:** passwords, passphrases, API keys or tokens written to the settings
  files, logs or the audit log, shown in error messages, or sent somewhere they shouldn't go.
* **SSH:** a connection proceeding without a host key check, or after a changed key without
  explicit confirmation; jump hosts bypassing either.
* **Hostile terminal output:** escape sequences from a program or server that make
  HikariTerm run commands, write or read files, read the clipboard, or open links without
  the user's action.
* **SFTP:** remote file names that make a download write outside the chosen folder (path
  traversal, absolute paths, device names on Windows).
* **The updater:** installing an update whose signature doesn't verify, or downgrading.
* **The AI assistant:** an answer, or text in the terminal, causing input to be sent
  without the user clicking Insert, or Insert pressing Enter.

Report privately through GitHub Security Advisories on this repository rather than in a
public issue. Only the latest release gets security fixes during the alpha.

## Limits by design

* Secret masking (for AI providers and MCP clients) is a best-effort filter, not a
  guarantee. Report patterns it misses as ordinary issues, unless the miss exposes a whole
  class of secret that it claims to cover.
* The local MCP endpoint is restricted to your own user account. Another program running as
  you can connect to it, but still has to get past the same approval prompts. Malware
  already running as your user, or as an administrator, is out of scope.
* Copies of terminal output that you choose to send, to an AI provider or an MCP client, are
  then handled by that service.

`mcp-audit.jsonl`, saved sessions and scrollback can contain host names, user names and
command output. Treat them with the same care as the systems they came from.
