<img src="assets/logo.svg" alt="" width="128">

# dinorex

A native Linux client for the [Rex](https://www.superlogical.com/rex) terminal server. It follows the Rex app for Mac as closely as it can. Written in Rust with GPUI and libghostty, for Wayland.

Unofficial: not made or endorsed by Superlogical, the company behind Rex.

## What works

- Sessions, tabs and split panes, always the same as in the `rex` command
- Tabs above, below, or in a sidebar on the left or on the right
- Dragging of tabs and panes: change their order, split, or give them a window of their own
- Floating windows over the panes: move, resize, split and zoom them, or minimize them to a corner
- The Quick Terminal: a panel over every app, from an edge of the screen
- Terminals with colors, mouse, images, links, dead keys and input methods
- What each program is doing: working, waiting for you, failed, finished. On its tab, on a card when the pointer rests on the tab, and in the list of the activity.
- Notifications and sounds of programs: in the window while you use it, on the desktop while you use another app. A click opens the pane.
- Tabs marked as unread, and muted tabs
- A question before a working program is closed, and Undo Close
- A command palette with every action, and lists to go to a session, a tab, a pane or a folder
- Search, jumps between prompts, and copy mode with the keys of vim
- Your own shortcuts, from the palette, `init.lua` or a file of the app, and `rex do`
- Every type of block: file browser, file viewer, and the plugins of your `init.lua`, with their own actions and keys
- Files: drop them on a terminal, a file browser or a viewer, drag them out, open, upload and download them. From a computer to another, they go through this one.
- Quick Look: pictures, text and folders, without leaving the terminal
- Servers on other computers, several at once: over `ssh`, HTTPS or a socket. Their sessions are in the sidebar and in the list of sessions, and come back by themselves after a cut.
- Each host with its color and its icon, in your order: drag them. The sidebar shows all of them, the online ones, or the ones that you tick.
- A pane that runs on another computer, in the session on screen: `New Pane on Host…`
- The questions of `ssh` (password, passphrase, key of the host) in the palette
- The ports, the microphone and the speaker of another computer, and your ports for its server. The microphone opens only when you say yes.
- Your sessions on a phone: `Pair Device with QR Code…` in the palette shows a code for the Rex app of the phone. No account is needed.
- A terminal open on two devices has the size of the one in use. The panes of a tab fit this window again when you move the pointer over it or type.
- Tailscale, in the settings of the server, with a notification when it stops, or needs you to sign in or to have the computer approved. Not tried yet with a real account.
- Questions from your scripts, with `rex.ui.input` and `rex.ui.pick`
- The keys that can come next, when a shortcut has several
- Your windows come back at the next start, and the screen stays when the server restarts
- After an update of Rex, a server of this computer that nobody uses starts again by itself when dinorex opens: only without any session or other client, and a switch in the settings turns it off
- Light and dark, as the desktop
- Settings over the window, with a search, and every one of them in the palette and for `rex do`
- 30 themes, yours from Ghostty or iTerm2, an editor of colors, and the theme of Omarchy
- The themes, the fonts and the text size of your Ghostty, brought over with one button
- Rex set up for your coding agents, or removed, one by one. The page says first which files change.
- Links such as `rex://settings/terminal/cursor`, to a setting, a session or a tab
- Diagnostics with live figures: processor, graphics card, network, requests to the server
- Every shortcut on one page: find one by its name or its keys, change it, add one, reset
- A toolbar and pane headers that hide until the pointer comes, and buttons that you hide one by one with a right click
- A start with the desktop, with a window or without one. Off until you turn it on in the settings.
- Web pages that may use the server of this computer, in Settings > Developer. The list is empty at first, and the server takes it when it starts again.

## Not there yet

- Pairing a phone with a server on *another* computer, from this one. With the server of this computer it works. For another one, show the code on that computer: a server gives it only there.
- Touch screens: nobody has one to test it

## Install

You need a Wayland desktop with Vulkan, the Rex server with its `rex` command, [Rust](https://rustup.rs), [mise](https://mise.jdx.dev) (it brings Zig) and `jq`.

```sh
mise install
./install.sh
```

This builds dinorex, puts it in `~/.local/bin` and adds it to the app launcher. Run it again to update.

## Options

| Option | |
| --- | --- |
| `--light`, `--dark` | Does not follow the desktop |
| `--tabs above`, `below`, `left` or `right` | Where the tabs are. The app remembers it. |
| `--remote` | The server of `REX_SOCK` is on another computer: files are copied, and ports forwarded |
| `--quick-terminal` | Shows the Quick Terminal, or hides it |
| `--toggle` | Shows dinorex, or hides it when it is in front |
| `--background` | Starts without a window |
| `--quit` | Ends dinorex, also when it has no window |
| `--new-window` | Opens another window |
| `FOLDER` | Opens a new tab there, also when dinorex is already running |
| `LINK` | Shows what a `rex://` link points to |

## Shortcuts

| Sessions and windows | |
| --- | --- |
| New session, new session on another computer | `Alt+N`, `Ctrl+Alt+Shift+N` |
| Command palette | `Ctrl+Shift+P` |
| Go to any session, tab or pane | `Alt+P` |
| The same list, only for sessions, panes or activity | `Ctrl+1`, `Ctrl+2`, `Ctrl+3` in the list |
| Activity: what the programs do | `Ctrl+.` |
| Change session, or type the name of a new one | `Alt+K`, then `Ctrl+1` to `Ctrl+9` |
| Refresh sessions | `Alt+R` |
| Undo close | `Ctrl+Shift+T` |
| New window, close window | `Ctrl+Shift+N`, `Ctrl+Shift+W` |
| Full screen | `F11` |
| Show or hide the sidebar | `Alt+/`, or two fingers sideways over the panes |
| Tabs in the bar or in the sidebar | `Ctrl+Shift+S` |
| Close the notice | `Ctrl+Shift+.` |
| Settings, the server | `Ctrl+,`, `Ctrl+Shift+,` |
| Show the hidden toolbar, the hidden pane header | `Ctrl+Alt+T`, `Ctrl+Alt+Shift+T` |

| Tabs | |
| --- | --- |
| New tab, close tab | `Alt+T`, `Ctrl+Alt+W` |
| Next, previous | `Ctrl+Tab`, `Ctrl+Shift+Tab` |
| Go to a tab | `Ctrl+Shift+1` to `Ctrl+Shift+9`. Hold `Ctrl+Shift` to see the numbers. |
| Move the tab | `Ctrl+Shift+Page Up`, `Ctrl+Shift+Page Down` |
| Filter the sidebar or the activity | `Ctrl+Alt+F` |
| Mark as unread | `Ctrl+Alt+U` |

| Panes | |
| --- | --- |
| Split right, down | `Alt+D`, `Alt+Shift+D` |
| Split to any side | `Alt+Shift+Arrow` |
| Split where there is the most room | `Ctrl+Shift+D` |
| Go to the pane on a side | `Ctrl+Alt+Arrow` |
| Next, previous | `Alt+]`, `Alt+[` |
| Back to where you were, forward: panes, zoom, activity | `Ctrl+Alt+[`, `Ctrl+Alt+]` |
| Move the pane | `Ctrl+Alt+Shift+Arrow`, or hold `Ctrl` and drag it |
| Zoom | `Ctrl+Shift+Enter` |
| Close | `Alt+W` |

| Floating windows | |
| --- | --- |
| Float the pane, or dock it | `Ctrl+Alt+Enter` |
| Minimize the window, or bring it back | `Ctrl+Alt+M` |
| Minimize all, or bring them back | `Ctrl+Alt+Shift+Enter` |
| Move it | Drag its header or along an edge, or hold `Ctrl+Alt` and drag it anywhere |
| Resize it | Drag an edge or a corner |
| Dock it with the mouse | Hold `Ctrl` while you drag it |

| Terminal | |
| --- | --- |
| Copy, cut, paste, select all | `Ctrl+Shift+C`, `X`, `V`, `A` |
| Open a link, preview it | `Ctrl`+click, `Ctrl+Shift`+click |
| Preview the files and links on screen | `Ctrl+Shift+Y`, then the arrows. `Enter` opens, `Esc` closes. |
| Scroll by a page | `Shift+Page Up`, `Shift+Page Down` |
| Scroll to the top, to the bottom | `Ctrl+Shift+Home`, `Ctrl+Shift+End` |
| Text size | `Ctrl+=`, `Ctrl+-`, `Ctrl+0`. Add `Alt` for all panes. |
| Find, next match, previous match | `Ctrl+Shift+F`, `Alt+G`, `Ctrl+Shift+G` |
| Previous prompt, next prompt | `Ctrl+Shift+Up`, `Ctrl+Shift+Down` |
| Copy mode | `Ctrl+Shift+M` |
| Open a folder in a new tab | `Ctrl+Shift+G`, when the find bar is closed |
| Insert a path | `Ctrl+Alt+I` |

### From any app

On Wayland, only the desktop can have shortcuts that work everywhere. The page Quick Terminal of the settings has the lines to add for Hyprland. For another desktop, make a shortcut that runs `dinorex --quick-terminal`. The panel needs a desktop with `wlr-layer-shell`, which GNOME does not have.

dinorex hides by closing its windows. It goes on without them, and opens them again at the next `dinorex --toggle`.

Once you have used the Quick Terminal, dinorex also goes on when you close its last window: its copies, forwarded ports and notifications stay. To end it, choose Quit dinorex in the command palette, or run `dinorex --quit`.

### Your own

The page Shortcuts of the settings has them all. In the command palette, `Ctrl+Enter` on an action changes its shortcuts.

`init.lua` works as in the Rex app for Mac: `rex.bind`, `rex.unbind`, sequences, modes, your own actions. A shortcut with `cmd` gets a key that Linux programs do not need: `cmd+t` is `Alt+T`. `crates/app/src/keymap/mac.rs` has the whole rule. The Super key works too.

The palette writes `~/.config/dinorex/shortcuts.json`, that comes before `init.lua`. You can also edit it:

```json
{
  "shortcuts": [{ "keys": "ctrl+b>c", "action": "client.tab.new" }],
  "removed": [{ "keys": "alt+t" }]
}
```

With Remote control on, in the settings, scripts can use the app. `rex client ls` gives its name, and `rex -C <name> actions` lists its actions.

### Other computers

`Add Remote Host…` in the palette takes an address. The page Remote Hosts of the settings changes, tests, orders and removes them. It also says whether your SSH agent answers, and how many keys it has.

| Address | |
| --- | --- |
| `ssh://me@studio` | Through your own `ssh`, with its configuration and its keys. Rex must be installed there. |
| `studio`, `studio:7297` | HTTPS, then HTTP. Without a port, 443 and 7297. |
| `https://studio.example` | HTTPS only |
| `/path/to/rex.sock` | A socket, such as one that `ssh -L` forwards |
| `foo://studio` | A network plugin of the `rex` command |

The hosts of `rex hosts` and of `init.lua` are offered there too, to add with a click. dinorex writes nothing in that list. `New Pane on Host…` uses the hosts that the server of the session knows.

The list of dinorex is in `~/.config/dinorex/hosts.json`, without any password: dinorex never keeps one, and asks again.

A server on another computer cannot control dinorex, whatever Remote control says. It opens no file here, and a link or a look at your clipboard needs your click.

dinorex remembers which server each host is. When another one answers at the address, or when two hosts are the same server, or a host has terminals on another one, it asks you before anything goes there. Until you answer, such terminals go through the host that has them. A window stays on its host when the host is disconnected.

`Show Only This Host`, in the menu of a host in the sidebar, leaves out the others. To choose several, use the button in the filter of the sidebar. New Session makes one on this computer while the host of the window is away.

### Settings

They are in `~/.config/dinorex/settings.json`, and your themes in `~/.config/dinorex/themes`. The app follows the files when you edit them, and says where a mistake is.

```sh
rex -C <name> do client.setting.interface.panes.density value=compact
```

### Links

`rex://settings/<page or setting>`, `rex://session/<id>` and `rex://tab/<id>` open from the browser, from a terminal and from `dinorex <link>`. A link only shows a place: it never runs a command and never changes a setting. The menu of a tab and of a session copies its link.

### Status of your programs

Coding agents that Rex knows show theirs by themselves, once they are set up on the page Integrations of the settings. Any program can, with the escape sequence OSC 7501:

```sh
status() { printf '\e]7501;state=%s:msg=%s\e\\' "$1" "$(printf %s "$2" | base64 | tr -d '\n')"; }
status working "Copying"; sleep 5; status done "All copied"
```

The states are `working`, `blocked`, `error`, `done`, `idle` and `clear`. The page Notifications of the settings says which ones show, notify or play a sound. The sounds are those of your desktop, from the package `sound-theme-freedesktop`, and `pw-play` of PipeWire plays them.

## For developers

- `scripts/shot.sh`: a screenshot of any window, taken in a hidden compositor
- `docs/research/protocol.md`: how a client talks to the Rex server
- `docs/research/stack.md`: the technical base and why
- `docs/research/features-triage.md`: the features, in build order
- `features/inventory.py`: lists the features of Rex and shows what a new release adds
- `vendor/PATCHES.md`: what is changed in GPUI

```sh
mise exec -- cargo test -p dinorex                # without a server
mise exec -- cargo test -p dinorex -- --ignored   # with its own private servers
```

## License

[Apache 2.0](LICENSE)
