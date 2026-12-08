# SFTP and the Files panel

Every SSH session can browse and transfer files over SFTP, on the same connection. Nothing extra to sign in to.

## Open the Files panel

Focus an SSH pane, then press **Ctrl+Shift+E** or click the folder button in the toolbar (**Files on the server**). The panel opens on the right, in the same place as the AI assistant (one at a time). It starts in your home folder and remembers the last folder for each session.

## Browse

- Double-click a folder to open it. Type a path in the path box and press Enter to jump there.
- Toolbar: **Up one folder** (or Backspace), **Home folder**, **Terminal's folder** (the shell's current folder; needs the shell to report it, see below), **Refresh**.
- Click to select, Ctrl+click to select several. Hover a row to see its permissions and size.

## Upload

- **Upload › Upload files…** or **Upload a folder…** uploads into the folder the panel shows.
- Or drag files and folders from Explorer or your file manager onto the Files panel.
- Or drop them onto the SSH terminal itself: they go to the shell's current folder (otherwise the Files panel's folder, otherwise your home folder). The overlay shows where.

## Download

Select items and click **Download selected**, or double-click a file. Choose a folder (it starts in Downloads). Folders download with everything inside. A file is written as `name.part` and renamed when complete.

## New folder, rename, delete

- **New folder** and **Rename** (one item selected) ask for a name.
- **Delete** (or the Delete key) permanently deletes the selected items on the server, including everything inside folders. There is no recycle bin.

## When a file already exists

HikariTerm asks once per upload or download: **Replace**, **Keep both** (the new copy becomes `name (1).ext`), **Skip existing** or **Cancel**. Folders are merged, and the choice applies to the files inside them too.

## Transfers

The Transfers panel opens when a transfer starts and shows progress, speed, and **Cancel** for each transfer. **Show in folder** opens a finished download. **Clear finished** tidies the list. Reopen the panel from the **Transfers** button in the status bar. Up to two transfers run at once per session; the rest wait.

## Following the shell's folder

Uploads into the terminal and **Terminal's folder** need the remote shell to report its current folder (the OSC 7 sequence). Many distributions already do. If not, add one of these to the server's shell startup file:

```bash
# ~/.bashrc
PROMPT_COMMAND='printf "\033]7;file://%s%s\007" "$HOSTNAME" "$PWD"'${PROMPT_COMMAND:+;$PROMPT_COMMAND}
```

```bash
# ~/.zshrc
chpwd() { printf '\033]7;file://%s%s\007' "$HOST" "$PWD"; }; chpwd
```

## Not available yet

Changing permissions, editing files in place, and dragging files out of the panel.
