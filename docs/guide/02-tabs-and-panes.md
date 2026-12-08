# Tabs and split panes

Each tab holds one or more panes, and each pane runs its own shell or SSH session.

## Tabs

- New tab: **+** in the tab bar, or **Ctrl+Shift+T** (repeats the focused pane's shell or session).
- Switch tabs: click a tab, or **Ctrl+Tab** / **Ctrl+Shift+Tab** (they wrap around).
- Close a tab: the **×** on the tab, a middle-click on it, or right-click › **Close tab**. Right-click › **Close other tabs** closes the rest. There is no confirmation, and closing ends the sessions in it.
- The tab label is the focused pane's shell or session name, with `(N)` when the tab has several panes. The title a program sets appears as the tab's tooltip.
- A dot on a tab means a pane in it has new output you haven't seen.

## Splitting a pane

- **Alt+Shift+=** splits right (side by side).
- **Alt+Shift+-** splits down (stacked).
- **Alt+Shift+D** splits along the longer side, keeping panes close to square.
- Or right-click a tab › **Split right** / **Split down**.
- To open a saved session in a split, right-click it in the sidebar › **Open in split to the right** or **Open in split below**.

The new pane runs the same shell or connection as the one it was split from, gets half the space and takes focus.

## Moving between panes

- **Alt+Arrow keys** move focus to the nearest pane in that direction.
- Click a pane to focus it. In a tab with several panes, the focused one has a thin accent outline.

## Resizing and closing panes

- Drag the divider between two panes to resize them (each side keeps at least 10%).
- **Ctrl+Shift+W** closes the focused pane; closing the last pane closes the tab. The neighbouring pane takes the space.

## Not available yet

Renaming or reordering tabs, moving panes between tabs, and saving layouts.
