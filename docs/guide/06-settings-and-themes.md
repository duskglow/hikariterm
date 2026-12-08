# Settings, layers and themes

Open Settings with **Ctrl+,** (press it again, or Ctrl+Shift+W, to close). Settings are saved automatically and apply immediately. The pages are **General**, **Terminal**, **Shell profiles**, **Color schemes**, **SSH keys**, **Known hosts**, **AI assistant**, **Claude & MCP**, **Keyboard** and **About & updates**.

## General

- **App theme**: **Use Windows setting** (follows the system light or dark mode; the default), **Light** or **Dark**.
- **Default shell** and **Open the default shell when HikariTerm starts**.
- **Show the sessions sidebar (Ctrl+Shift+B)**.
- **Settings folder** shows where settings live, with an **Open** button.

## Settings layers

Terminal settings (fonts, colors, cursor, behavior, padding) come in layers. Each layer only stores what you change, and everything else is inherited from the layer below:

1. **Default** (built in)
2. **Global**: **Settings › Terminal**
3. **Folder**: right-click a folder in the sidebar › **Terminal settings…** (nested folders apply from the top down)
4. **This session**: right-click a saved session › **Terminal settings…**

Under each setting, the caption says where its value comes from (**From Global**, for example) or what it overrides. An overridden setting has an accent bar on the left and a reset button that goes back to the inherited value.

Example: to give all production servers a red scheme, put them in a folder, right-click the folder › **Terminal settings…**, and set **Color scheme** there.

## Terminal settings and defaults

- **Font**: **Font family** (Cascadia Mono; suggests installed monospace fonts), **Font size** (14), **Font weight** (normal), **Bold font weight** (bold), **Line height** (1.1), **Letter spacing (px)** (0).
- **Colors**: **Color scheme** (**Follow app theme**), **Show bold text in bright colors** (off), **Minimum contrast ratio** (1 = off; 4.5 is WCAG AA).
- **Cursor**: **Cursor shape** (Bar, Block or Underline; Bar), **Blinking cursor** (on).
- **Behavior**: **Scrollback lines** (10000), **Bell** (**Flash the terminal**, **Play a sound** or **Do nothing**), **Copy text when selected** (off), **Right-click** (**Copy selection, or paste**), **Word separators** (characters that end a word when double-clicking).
- **Layout**: **Padding (px)** (8).

## Color schemes

Built in: Hikari Dark, Hikari Light, Campbell, One Half Dark, One Half Light, Solarized Dark, Solarized Light, Dracula and Tango Dark. **Follow app theme** uses Hikari Dark or Hikari Light to match the app.

In **Settings › Color schemes**:

- **Use** makes a scheme the global default. To use a scheme for one folder or session only, set **Color scheme** in its **Terminal settings…**.
- **Import file…** imports Windows Terminal schemes (`.json`) or iTerm2 schemes (`.itermcolors`).
- **Paste Windows Terminal JSON…** imports a scheme copied from Windows Terminal's settings, then click **Import**.
- Imported schemes show **Imported** and can be deleted. One with the same name as a built-in scheme replaces it (**Replaced**); deleting it brings the built-in back.

There is no scheme editor; import a scheme instead.

## Where settings are stored

- Windows: `%APPDATA%\hikariterm`. Linux: `~/.config/hikariterm`.
- `config.toml` holds general, terminal, profile, scheme, SSH key, AI and MCP settings. `sessions.toml` holds folders and saved sessions. Both can be edited by hand while HikariTerm is closed.
- If a file has an error, HikariTerm renames it to `config.toml.bak-<time>` (or `sessions.toml.bak-<time>`), starts with defaults for that file, and shows a warning bar at the top of the window naming the backup. Fix the backup and rename it back to restore your settings.
- Passwords, passphrases and API keys are never in these files; they are kept in the operating system's credential store.
