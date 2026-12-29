# Features triage

The checklist is `features/FEATURES.md`: every entry has a lot there, and the reason when it is skipped.
This page gives the build order inside each lot, and the default shortcuts.

| | Entries | Without duplicates |
| --- | --- | --- |
| Lot 1 | 356 | 295 |
| Lot 2 | 149 | 120 |
| Lot 3 | 45 | 34 |
| Lot 4 | 473 | 321 |
| Lot 5 | 180 | 135 |
| server | 498 | 498 |
| skip | 237 | 237 |
| Total | 1938 | 1640 |

- **server**: the Rex server or the `rex` CLI already does it. The client has nothing to build.
- **skip**: macOS or Windows only, app updates (our package manager does them), Rex name and logo, window size and position (Hyprland decides), removed features, plain bug fixes.
- **Duplicates** are changelog lines that an action, a setting or another line already covers.
- **Setting rows are in lot 4**, except those of lot 5 features, plus New Quick Switcher and Remote Control (lot 2) and Rex Microphone (lot 3). The behavior ships earlier with the Mac default, so lot 1 reads its values from one settings struct from day one.

Sizes: S is a day or less, M a few days, L a week or more, for one person. They are guesses.

## Lot 1: window, sessions, tabs, splits, terminal

| # | Group | Size | Needs |
| --- | --- | --- | --- |
| 1 | Connection: handshake, session state, events, resume after a drop, API revision fallback | L | |
| 2 | Terminal drawing: snapshot and stream, colors, all text styles, cursor, fallback fonts, box and Powerline glyphs, synchronized output | L | 1 |
| 3 | Keyboard: Kitty and legacy encoding, dead keys, input methods shown inline, physical key positions | M | 2 |
| 4 | Terminal size and ownership between clients | M | 1, 2 |
| 5 | Mouse, selection, clipboard: reporting, 60% cell rule, block selection, paste warning, image paste, OSC 52 | M | 2, 3 |
| 6 | Scrollback: wheel, pages, top and bottom, scrollbar | S | 2 |
| 7 | Layout: splits, dividers, balance, focus, zoom, move, resize, pane headers | L | 2, 4 |
| 8 | Tabs and sessions: sidebar (left, right) and tab bar (above, below), create, close, reorder, select several | L | 7 |
| 9 | Program icons and smart titles | M | 8 |
| 10 | Close confirmation, undo close, notices, error and reconnect screens | M | 7, 8 |
| 11 | Animations: panes spring, zoom, sidebar, terminal text stays still meanwhile | M | 7, 8 |
| 12 | Drag and drop: panes, tabs, tabs between sessions, tear off into a window | L | 7, 8 |
| 13 | Several windows, restore after a restart | M | 8 |
| 14 | Kitty graphics, with animation and Unicode placeholders | M | 2 |
| 15 | Links: OSC 8, paths in plain text, open, copy | M | 5 |

Only the changelog says:

- The client applies split, close and focus at once, before the server answers, then reconciles. Focus shows immediately (preview.7, .23). Requests carry an `idempotency_key` so a retry makes no duplicate.
- Actions name their target window and pane, so repeated shortcuts hit the right one. A held split key makes one pane only.
- A dropped connection resumes for 60 seconds. The last screen stays, marked "Reconnecting…". Titles and icons stay too.
- The device in use controls the size and theme of a shared terminal. Typing, or moving the pointer over the focused window, takes control back. Switching tab must not send a resize when the size is the same.
- A click on an unfocused pane only focuses it. The program does not get the click.
- Selected cells need a 60% drag. Shift+click extends the selection. Typing clears it, and so does scrolling in a program that handles scrolling itself.
- If the clipboard has nothing to paste as text, the key goes to the program. This keeps Ctrl+V useful in Vim.
- The cursor blinks only if the program asks for it, is hollow in an unfocused window, and disappears once the program has exited.
- Autobalance is on by default. A divider moved by hand stays where it is until Balance Splits.
- Closing asks first if a program is working, blocked or just finished, or if a hidden tab printed something unseen. The close shortcut pressed again confirms.
- Closing a tab goes to the last used tab, not to its neighbor. Directional focus only goes to a pane that shares an edge.
- Undo Close only works for closes the client marked as undoable. Programs keep running until the time is up.
- Vertical padding is 0 by default. Bold is 300 heavier than the chosen weight.
- Clipboard writes above 48 KB arrive as an event only: the client fetches the data with `clipboard_read`.
- File names printed by docker, kubectl or telnet shells must not become local links.
- Clear Terminal and Reset Terminal are not Mac actions. The server offers them as block actions (`rex actions`).
- Covered windows stop drawing, and idle terminals sleep between cursor blinks.

## Lot 2: palette, shortcuts, search, copy mode, init.lua

| # | Group | Size | Needs |
| --- | --- | --- | --- |
| 1 | Action registry: one list of actions, arguments and "available now", used by menus, keys, palette and scripts | M | lot 1 |
| 2 | Keymap: defaults, then `init.lua`, then the app's own file. Sequences, modes, positions, reload | L | 1 |
| 3 | Command palette: fuzzy search, several words, pages, dimmed actions with a reason | M | 1 |
| 4 | Rename prompts, session switcher, Go to Anything, Move Pane to Tab | M | 3 |
| 5 | Change Shortcut page and key recorder | M | 2, 3 |
| 6 | Key hints: toast, full panel, tab keycaps while the modifiers are held | S | 2 |
| 7 | Find bar, jump between prompts | M | lot 1 (6) |
| 8 | Copy mode | L | 2, 7 |
| 9 | Go to Directory, Insert Path, Insert File | M | 3 |
| 10 | Navigate Back and Forward | S | 1 |
| 11 | Remote control: `rex do`, `rex.ui.input` and `rex.ui.pick`, `rex app` through `REX_APP` | M | 1, 3 |

Only the changelog says:

- A shortcut that cannot act now does nothing. It never types into the terminal.
- Ctrl+J, K, N and P always move inside an open list, even if bound elsewhere.
- The palette goes back to the same row when leaving a page, and starts at the top when opened.
- A click outside closes the list and also reaches what was clicked.
- Lists must not close when the pointer moves over another window. Hyprland focuses on hover, so this matters here.
- Hand edits of the app's shortcut file are picked up live, not overwritten.
- Find highlights move in the same frame as the text.
- The best match is selected first. A name typed in the session switcher becomes the name of the new session.
- The client fires `terminal.url_clicked`, so that scripts can react to links.

## Lot 3: all the blocks

| # | Group | Size | Needs |
| --- | --- | --- | --- |
| 1 | Any block with a terminal interface: typing, find, copy mode, font size | M | lots 1, 2 |
| 2 | Block actions and keys: in the palette, rebindable, per block type, refreshed when plugins change | M | lot 2 (1, 2) |
| 3 | File browser and viewer blocks, open and drop | S | 1, 2 |
| 4 | Filesystem block, the client's end: uploads, downloads, progress, cancel | L | 1 |
| 5 | Drag and drop with the desktop and between machines | L | 4 |
| 6 | Quick Look | M | 4, lot 1 (15) |
| 7 | Tunnel blocks, the client's end (dial and listen) | M | lot 1 (1) |
| 8 | Onboarding block and its pages | M | 1, themes of lot 4 |
| 9 | Microphone and speaker blocks, the client's end | L | lot 1 (1) |

Only the changelog says:

- A dropped file goes to the shell's folder at a prompt, or to the uploads folder when a program runs. The server quotes the paths.
- An existing file is never overwritten. A script, app or installer asks before it opens.
- A key bound to a block action wins over the app's own shortcut.
- A large paste goes to the server as one dropped `text/plain` item, up to 2 MB.

## Lot 4: settings, themes, notifications, activity

| # | Group | Size | Needs |
| --- | --- | --- | --- |
| 1 | Settings store, live reload, one action per setting (`client.setting.*`) | M | lot 2 (1) |
| 2 | Settings window: pages, search, previews, `rex://settings` links | L | 1 |
| 3 | Themes: light and dark pair, 256 colors, picker, Ghostty and iTerm import, editor | L | 1 |
| 4 | Appearance: glass and classic, tint, inactive panes, active pane highlight | L | 3 |
| 5 | Terminal settings: fonts, cursor, selection, colors, contrast | M | 1 |
| 6 | Cursor shaders | M | 5 |
| 7 | Toolbar and pane header on hover or hidden, reveal | M | 1 |
| 8 | Program status: tab dots, messages, hover cards | M | lot 1 (8) |
| 9 | Activity: by priority or by session, filter, mark as unread, mute | M | 8 |
| 10 | Desktop notifications, sounds, badge | M | 8 |
| 11 | Shortcuts page | M | 2, lot 2 (5) |
| 12 | Agents integration, server status, diagnostics, debug info | M | 2 |

Only the changelog says:

- Status comes only from OSC 7501. Never guess it from the screen.
- Sounds and notifications follow the main program, not its sub-agents. A cancelled agent sends no Done.
- A notification goes away when its pane is seen, moves on or closes. A newer Done replaces the older one.
- Mark as Unread never plays a sound. A muted tab keeps its dot.
- "Fill with program colors" needs a program that paints the whole screen or sets its background. One colored cell must not spread.
- Contrast fixes change only the drawing, keep the hue, and leave readable text alone.
- Glass on the Mac depends on the system. Here, blur behind the window comes from Hyprland, so it needs its own check against the captures.

## Lot 5: remote hosts, floating windows, Quick Terminal

| # | Group | Size | Needs |
| --- | --- | --- | --- |
| 1 | Several servers at once: hosts in the sidebar, connect, disconnect, reorder, New Session on Host | L | lot 1 (1, 8) |
| 2 | `ssh://` hosts: questions in the palette, agent choice, waiting and error states | L | 1, lot 2 (3) |
| 3 | HTTP, Unix socket and network plugin addresses, blocks from another host | M | 1 |
| 4 | Port forwards, `rex open`, sign-ins that return to localhost | M | 2, lot 3 (7) |
| 5 | Remote Hosts settings page | M | 1, lot 4 (2) |
| 6 | Floating windows: float, dock, drag, resize, zoom, splits inside | L | lot 1 (7, 12) |
| 7 | Minimized floating windows: capsules in a corner | M | 6 |
| 8 | Quick Terminal and Toggle Visibility: layer-shell window, called by a Hyprland bind | M | lot 1 (13) |
| 9 | Tailscale and pairing screens | L | 5 |

Only the changelog says:

- A host without a port tries 443 and 7297 together. An `https://` address never falls back to HTTP.
- ssh stops after three refusals, and time spent typing a password does not count as a timeout. After a failed answer it waits for Retry.
- Terminals of a host that comes back reopen by themselves.
- Two saved hosts that lead to the same server connect once.
- Closing the last tiled pane docks a floating one instead of closing the tab. A zoomed pane stays zoomed under a floating one.
- Panes from a block on another host connect straight to that host.

## Default shortcuts

Rule: Cmd becomes Ctrl. When a shell or a program needs that Ctrl key, follow Rex for Windows.
In practice this gives a simple pattern:

- Cmd+letter becomes **Alt+letter** (Windows does this for Alt+K and Alt+D).
- Cmd+Shift+key becomes **Ctrl+Shift+key**.
- Cmd+Option+key becomes **Ctrl+Alt+key**.

"Windows" in the last column means the changelog gives that exact key. The changelog does not list all Windows defaults, so "pattern" marks our choice.

| Action | Mac | Ours | Why |
| --- | --- | --- | --- |
| New Session | Cmd+N | `Alt+N` | Ctrl+N is next line in shells; pattern |
| New Window | Cmd+Shift+N | `Ctrl+Shift+N` | rule |
| New Session on Host | Cmd+Option+N | `Ctrl+Alt+N` | rule |
| New Tab | Cmd+T | `Alt+T` | Ctrl+T is used by shells and fzf; pattern |
| Undo Close | Cmd+Shift+T | `Ctrl+Shift+T` | rule, same as browsers |
| Close, Close Pane | Cmd+W | `Alt+W` | Ctrl+W deletes a word; pattern |
| Close Tab | Cmd+Option+W | `Ctrl+Alt+W` | rule |
| Close Window | Cmd+Shift+W | `Ctrl+Shift+W` | rule |
| Full Screen | Ctrl+Cmd+F | `F11` | Ctrl twice is impossible; Linux habit |
| Command Palette | Cmd+Shift+P | `Ctrl+Shift+P` | rule |
| Go to Anything | Cmd+P | `Alt+P` | Ctrl+P is previous line; pattern |
| Change Session | Cmd+K | `Alt+K` | Windows |
| Refresh Sessions | Cmd+R | `Alt+R` | Ctrl+R searches history; pattern |
| Settings | Cmd+, | `Ctrl+,` | rule, same on Windows |
| Diagnostics | Cmd+Shift+, | `Ctrl+Shift+,` | rule |
| Dismiss Notice | Cmd+Shift+. | `Ctrl+Shift+.` | rule |
| Toggle Activity | Cmd+. | `Ctrl+.` | rule |
| Toggle Sidebar | Cmd+/ | `Alt+/` | Ctrl+/ is undo in shells and editors; pattern |
| Focus Tab Filter | Cmd+Option+F | `Ctrl+Alt+F` | rule |
| Toggle Toolbar Layout | Cmd+Shift+S | `Ctrl+Shift+S` | rule |
| Reveal Toolbar | Cmd+Option+T | `Ctrl+Alt+T` | rule |
| Reveal Pane Header | Cmd+Option+Shift+T | `Ctrl+Alt+Shift+T` | rule |
| Mark as Unread | Cmd+Option+U | `Ctrl+Alt+U` | rule |
| Next Tab | Ctrl+Tab, Cmd+Shift+] | `Ctrl+Tab`, `Ctrl+Shift+]` | rule |
| Previous Tab | Ctrl+Shift+Tab, Cmd+Shift+[ | `Ctrl+Shift+Tab`, `Ctrl+Shift+[` | rule |
| Go to Tab 1 to 9 | Cmd+1 to 9 | `Ctrl+Shift+1`, `Ctrl+Shift+2`, `Ctrl+Shift+3`, `Ctrl+Shift+4`, `Ctrl+Shift+5`, `Ctrl+Shift+6`, `Ctrl+Shift+7`, `Ctrl+Shift+8`, `Ctrl+Shift+9` | Windows; Ctrl+6 is used by Vim. Physical keys |
| Move Tab Backward | Ctrl+Shift+Up | `Ctrl+Shift+PageUp` | prompts take Ctrl+Shift+Up; old Mac default |
| Move Tab Forward | Ctrl+Shift+Down | `Ctrl+Shift+PageDown` | same |
| Split Right | Cmd+D, Cmd+Shift+Right | `Alt+D`, `Alt+Shift+Right` | Ctrl+D ends the shell; Windows for Alt+D |
| Split Down | Cmd+Shift+D, Cmd+Shift+Down | `Alt+Shift+D`, `Alt+Shift+Down` | Best Fit has Ctrl+Shift+D on Windows; ours |
| Split Left | Cmd+Shift+Left | `Alt+Shift+Left` | the four arrows stay together; ours |
| Split Up | Cmd+Shift+Up | `Alt+Shift+Up` | prompts take Ctrl+Shift+Up; ours |
| Split Best Fit | Cmd+Enter | `Ctrl+Shift+D` | Windows; Ctrl+Enter goes to programs |
| Zoom Pane | Cmd+Shift+Enter | `Ctrl+Shift+Enter` | rule |
| Focus Pane Left | Cmd+Option+Left | `Ctrl+Alt+Left` | rule; Windows has it too, next to Alt+arrows |
| Focus Pane Right | Cmd+Option+Right | `Ctrl+Alt+Right` | same |
| Focus Pane Up | Cmd+Option+Up | `Ctrl+Alt+Up` | same |
| Focus Pane Down | Cmd+Option+Down | `Ctrl+Alt+Down` | same |
| Focus Previous Pane | Cmd+[ | `Alt+[` | Ctrl+[ is Escape; pattern |
| Focus Next Pane | Cmd+] | `Alt+]` | Vim uses Ctrl+]; pattern |
| Navigate Back | Cmd+Option+[ | `Ctrl+Alt+[` | rule |
| Navigate Forward | Cmd+Option+] | `Ctrl+Alt+]` | rule |
| Move Pane Left | Cmd+Option+Shift+Left | `Ctrl+Alt+Shift+Left` | rule |
| Move Pane Right | Cmd+Option+Shift+Right | `Ctrl+Alt+Shift+Right` | rule |
| Move Pane Up | Cmd+Option+Shift+Up | `Ctrl+Alt+Shift+Up` | rule |
| Move Pane Down | Cmd+Option+Shift+Down | `Ctrl+Alt+Shift+Down` | rule |
| Float Pane | Cmd+Option+Enter | `Ctrl+Alt+Enter` | rule |
| Minimize Floating Window | Cmd+Option+M | `Ctrl+Alt+M` | rule |
| Minimize All Floating | Cmd+Option+Shift+Enter | `Ctrl+Alt+Shift+Enter` | rule |
| Copy | Cmd+C | `Ctrl+Shift+C` | Ctrl+C stops the program |
| Cut | Cmd+X | `Ctrl+Shift+X` | same family as Copy and Paste; only does something in a text field |
| Paste | Cmd+V | `Ctrl+Shift+V` | our choice: Ctrl+V stays with the program |
| Select All | Cmd+A | `Ctrl+Shift+A` | Ctrl+A is start of line |
| Enter Copy Mode | Cmd+Shift+C | `Ctrl+Shift+M` | Windows; Ctrl+Shift+C copies |
| Find | Cmd+F | `Ctrl+Shift+F` | Windows; Ctrl+F is used by shells |
| Find Next | Cmd+G | `Alt+G` | Ctrl+G cancels in shells; pattern |
| Find Previous (find bar open), Go to Directory | Cmd+Shift+G | `Ctrl+Shift+G` | rule |
| Insert Path | Ctrl+Cmd+I | `Ctrl+Alt+I` | Ctrl twice is impossible; ours |
| Quick Look | Cmd+Y | `Ctrl+Shift+Y` | Windows; Ctrl+Y pastes in shells |
| Previous Prompt | Cmd+Up | `Ctrl+Shift+Up` | Windows |
| Next Prompt | Cmd+Down | `Ctrl+Shift+Down` | Windows |
| Scroll to Top | Cmd+Home | `Ctrl+Shift+Home` | Windows; Ctrl+Home goes to programs |
| Scroll to Bottom | Cmd+End | `Ctrl+Shift+End` | Windows |
| Scroll Page Up | Cmd+PageUp | `Shift+PageUp` | Vim uses Ctrl+PageUp; Linux habit |
| Scroll Page Down | Cmd+PageDown | `Shift+PageDown` | same |
| Increase Font Size | Cmd+=, Cmd+Shift+= | `Ctrl+=`, `Ctrl+Shift+=` | rule |
| Decrease Font Size | Cmd+- | `Ctrl+-` | rule; Ctrl+Shift+- must reach the program |
| Reset Font Size | Cmd+0 | `Ctrl+0` | rule |
| Word left, word right | Option+Left, Option+Right | `Alt+Left`, `Alt+Right` | sent to the shell as on the Mac |

No default:

- **Start of line, end of line, delete line** (Cmd+Left, Right, Backspace): Home, End and Ctrl+U already do it.
- **Quick Terminal, Toggle Visibility**: the Mac has none. The Windows key, Super+`, is Omarchy's Quake console here.
- **Install Update, Relaunch when Idle**: skipped features.

Copy mode keeps the Mac keys. Its Cmd+Shift+arrows become Ctrl+Shift+arrows, and its keys win over the table while the mode is on, including Ctrl+V for block selection.

In lists: Cmd+Enter becomes Ctrl+Enter, Cmd+Up and Down become Ctrl+Up and Down, Option+Up and Down become Alt+Up and Down. Forget a recent path (Cmd+Backspace) becomes Shift+Delete, because Ctrl+Backspace deletes a word.

Mouse: open a link with Ctrl+click, Quick Look with Ctrl+Shift+click, pick up a pane with Ctrl+drag, a floating window with Ctrl+Alt+drag, select a block with Alt+drag, change the font size with Ctrl+wheel. Holding Ctrl+Shift shows the tab keys.

### Collisions

- Checked by script on 2026-12-28: the 83 keys of the table are all different, and none is among the 238 Hyprland binds. Nearly all of those use Super.
- Alt+Space, Ctrl+Alt+Space, Ctrl+Space, Alt+Tab, Ctrl+Alt+Tab, Ctrl+Alt+Delete, F9 and Escape are bound in Hyprland, some of them passed on. We use none of them.
- **Our window must carry Omarchy's `terminal` tag.** Super+C and Super+V send Ctrl+Shift+C and Ctrl+Shift+V only to windows with that tag. Without it, Super+C sends Ctrl+C and stops the running program. The tag comes from `/usr/share/omarchy/default/hypr/apps/terminals.lua`, so we need a window rule for our app id.
- Alt+letter keys we take from the shell: Alt+D (delete word), Alt+T (swap words), Alt+R, Alt+P, Alt+N, Alt+K, Alt+W, Alt+G, Alt+/. Alt+B, Alt+F and Alt+. still reach it.
- Ctrl+Shift+T and Ctrl+Shift+W do not do what other Linux terminals do (new tab, close tab).

## Open questions

- **Windows extras** (Compose Input, a list of shells, font features, hiding a single tab's bar, trimming pastes) are skipped, because the target is the Mac app. Compose Input is the one worth a second look.
- **Tray icon** is skipped with the Mac menu bar item. An Omarchy bar widget could replace it.
- **Badge**: kept in lot 4, but it is not checked that the Omarchy dock can show one.
- **Display P3 and trackpad gestures**: kept in lot 4, support in GPUI on Wayland is not checked.
- **Tailscale and pairing screens**: kept in lot 5, although `rex server tailscale` already does it from a terminal.

## Limits of the inventory

- `inventory.py` leaves out changelog lines that start with "Fix:". Some define behavior: for example "Ctrl+[ now sends Escape instead of moving to the previous pane" (Windows preview.56).
- It does not list the actions that blocks offer. `rex actions` does, for example Clear Terminal and all the file browser and viewer keys.
- A changelog line that Rex rewords shows up as one new and one gone entry, and has to be sorted again.
