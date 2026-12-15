# Updates and installers

## Which installer to use (Windows)

- **`HikariTerm_<version>_x64-setup.exe`**: installs for your user account only, without administrator rights. The right choice for most people.
- **`HikariTerm_<version>_x64_en-US.msi`**: installs into Program Files for everyone on the computer. It asks for administrator permission when installing and again for each update. Meant for shared or managed computers.

Both update themselves; the updater uses the same kind of installer you installed with. The installers aren't code-signed yet, so Windows may show "Windows protected your PC": choose **More info**, then **Run anyway**.

## Linux

Packages are available as `.deb`, `.rpm` and AppImage, for x86-64.

## Updates

- **Settings › About & updates** shows your version. **Check for updates** checks now.
- With **Check for updates when HikariTerm starts** on (the default), HikariTerm checks quietly a few seconds after starting. A new version shows **Update to X** in the status bar.
- **Install and restart** downloads the update, closes HikariTerm, installs it and starts it again. Open shells and SSH connections are closed and running transfers stop, so finish your work first or choose **Not now**.
- Updates are checked against a signature built into the app before they are installed. Pre-releases aren't offered.
- Copies you build yourself don't update; the About page says so.
- If HikariTerm came with your Linux distribution or from its package repository, the distribution provides the updates: update it with your package manager (for example `apt upgrade`). The About page says "Updating is managed externally" and may name who packaged it.

## Your settings

Updating keeps your settings, saved sessions, keys and known hosts. They live in `%APPDATA%\hikariterm` (Windows) or `~/.config/hikariterm` (Linux): `config.toml`, `sessions.toml`, `known_hosts`, `keys/` and `mcp-audit.jsonl`. Passwords, passphrases and API keys are in the operating system's credential store. **Settings › General › Settings folder › Open** opens the folder.
