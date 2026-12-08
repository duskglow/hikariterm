# Getting started and shells

HikariTerm is a terminal for Windows and Linux with local shells, SSH, SFTP, an AI assistant and an MCP server. This guide describes the version it ships with.

## Opening a shell

- Click **+** at the end of the tab bar. The menu lists **Shells** (every visible shell profile) and, if you have any, **Saved sessions** (up to 15, alphabetical).
- **Ctrl+Shift+T** opens a new tab running the same thing as the focused pane. With no tabs open it starts the default shell.
- With no tabs open, the window shows **No open sessions** and one button per shell.
- By default HikariTerm opens the default shell when it starts. Turn this off in **Settings › General › Open the default shell when HikariTerm starts**.

## Which shells are listed

HikariTerm finds shells on its own:

- **Windows:** PowerShell 7 (`pwsh.exe` on PATH or in `C:\Program Files\PowerShell\7`), Windows PowerShell, Command Prompt, Git Bash (from `C:\Program Files\Git`), and one **WSL: <distro>** entry per installed WSL distribution (Docker Desktop's distributions are skipped).
- **Linux:** your `$SHELL` plus the shells in `/etc/shells`, each started as a login shell.

Every local shell gets `TERM=xterm-256color`, `COLORTERM=truecolor` and `TERM_PROGRAM=HikariTerm`, and starts in your home folder unless a profile or saved session sets a starting directory.

## Default shell

Choose it in **Settings › General › Default shell**. It is opened at startup and by Ctrl+Shift+T when no tab is open. **First available** means the first visible profile. You can also click **Make default** on a profile in **Settings › Shell profiles**.

## Shell profiles

**Settings › Shell profiles** lists the detected shells (badge **Detected**) and your own (badge **Custom**).

- **Add profile** creates a custom profile. Fill in **Name**, **Program** (full path, or a program on PATH), **Arguments** (use quotes for arguments with spaces, for example `-d "My Distro"`), **Starting directory** and **Environment variables** (one `NAME=value` per line).
- **Hide** removes a detected shell from the menus; **Show** brings it back.
- Custom profiles can be deleted with the bin button.

## Saved sessions and the sidebar

The **Sessions** sidebar on the left holds saved sessions (local shells or SSH connections) in folders. Show or hide it with **Ctrl+Shift+B** or the panel button at the left of the tab bar; drag its right edge to resize it.

- **+ (New session)** in the sidebar header saves a shell or SSH connection with its own name, folder, starting directory and terminal settings. **New folder** creates a folder.
- Open a saved session by double-clicking it, selecting it and pressing Enter, or right-clicking it and choosing **Open in new tab**, **Open in split to the right** or **Open in split below**.
- Right-click a session for **Edit…**, **Terminal settings…**, **Duplicate** and **Delete**. Deleting a saved session doesn't close tabs that use it.
- Right-click a folder for **New session here…**, **New folder here…**, **Rename or move…**, **Terminal settings…** and **Delete** (which also deletes everything inside it).
- To move a session to another folder, use **Edit…** and change **Folder**. Folders move with **Rename or move…**. There is no drag and drop in the tree.
- **Filter sessions** at the top of the sidebar filters by name.

## When a shell exits

The pane stays open and shows `[process exited with code N] Press Enter to start it again.` (for SSH: `[connection closed…] Press Enter to reconnect.`). Press **Enter** in the pane to start the same shell or connection again. A tab whose panes have all exited shows its label in faded italics.

## Copy, paste and links

- **Ctrl+Shift+C** copies the selection, **Ctrl+Shift+V** pastes.
- **Right-click** copies the selection if there is one, otherwise pastes. Change this under **Settings › Terminal › Right-click** (**Copy selection, or paste**, **Always paste**, **Do nothing**).
- **Copy text when selected** (off by default) copies as soon as you select.
- Links in the terminal open in your browser when clicked.
- Tab goes to the shell (for completion), not to the app.

## Drag and drop files

- Drop files or folders onto a **local** shell to type their paths (quoted when needed).
- Drop files onto an **SSH** pane to upload them to the shell's current folder (or the Files panel's folder, or your home folder). See the SFTP page.

## Not available yet

There is no search in the terminal output and no keyboard zoom; change the font size in **Settings › Terminal › Font size**.
