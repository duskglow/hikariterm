# SSH connections and sign-in

## Quick connect

Type `user@host` or `user@host:port` in the **Quick connect** box at the top of the Sessions sidebar and press Enter (or click **Connect**). IPv6 addresses go in brackets: `user@[2001:db8::1]:2222`. A quick connection isn't saved, uses only the SSH agent and passwords, and can't save a password.

## Saving a connection

1. Click **+ (New session)** in the Sessions sidebar header, or right-click a folder › **New session here…**.
2. Enter a **Name**, choose a **Folder** if you like, and set **Connection** to **SSH**.
3. Fill in **Host**, **Port** (22) and **Username**.
4. Optional:
   - **SSH key**: a key from the key manager, tried first. Add keys in **Settings › SSH keys**.
   - **Also try keys from the SSH agent or Pageant** (on by default).
   - **Password**: saved in the operating system's credential store, never in HikariTerm's files. Leave it empty to be asked when connecting. **Forget it** removes a saved password.
   - **Jump host**: see below.
   - **Terminal type (TERM)**: empty means `xterm-256color`.
   - **Keepalive (s)**: 30 by default; 0 turns keepalives off.
   - **AI provider**: which assistant provider answers questions about this session.
5. Click **Create**. Double-click the session in the sidebar to connect.

Edit a saved connection with right-click › **Edit…**. **Duplicate** makes a copy to change.

## Jump hosts

A jump host (like OpenSSH's ProxyJump) is another **saved** SSH session that HikariTerm connects through.

1. Save the jump server itself as an SSH session first (for example "bastion").
2. Create or edit the target session (right-click › **Edit…**).
3. In **Jump host**, pick the saved jump session instead of **(none, connect directly)**.
4. Click **Save** and connect.

Each hop signs in and has its host key checked separately, using that saved session's key, agent and password settings. For a chain of several hops, give the jump session its own jump host (up to 8 levels). While connecting, the terminal shows `Opening a tunnel through <jump> to <host:port>…`.

## How HikariTerm signs in

It tries, in order, whatever the server allows:

1. The session's **SSH key** (asking for the passphrase if it has one).
2. Keys from the SSH agent, if the switch is on. On Windows: the OpenSSH agent service, then Pageant. On Linux: the agent in `SSH_AUTH_SOCK`.
3. The saved password.
4. Keyboard-interactive sign-in, for two-step codes and one-time passwords: a dialog shows each question from the server.
5. A password prompt (up to 3 attempts).

When HikariTerm asks for a password or passphrase, tick **Save in Windows Credential Manager once it works** to keep it (on Linux it goes to the Secret Service keyring). It is saved only after sign-in succeeds. Client certificates aren't supported.

## Host keys

HikariTerm always checks the server's host key, against its own `known_hosts` file (in the settings folder) and your `~/.ssh/known_hosts` (which it only reads, never changes).

- **Unknown host**: check the fingerprint, then choose **Trust and connect** (saves the key), **Connect once** (doesn't save it) or **Cancel**.
- **Host key has changed**: this can mean an attack. **Cancel connection** is the default. If you know why the key changed (the server was reinstalled, for example), tick **I know why this key changed and want to replace the saved one**, then **Replace key and connect**.
- **Settings › Known hosts** lists the keys HikariTerm has saved. Remove one to be asked again on the next connection.

## Reconnecting

When a connection closes, the pane shows `[connection closed…] Press Enter to reconnect.` Press Enter to connect again in the same pane.

## Not available yet

Port forwarding, X11 forwarding, agent forwarding, importing `~/.ssh/config`, and a per-session startup command or environment variables.
