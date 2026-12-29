# Rex client protocol (server 1.1.0-preview.4, API revision 69)

Tested on 2026-12-28 against a private server. Scripts: `docs/research/protocol/`.

- **P** = proved by a script here, by the live tests of `crates/rex-client`, or by a probe that was not kept (the limits of files, drops and tunnels). **D** = from Rex's docs only. **P/D** = documented, and seen working.
- **Best source**: the server serves its own protocol manual. `curl --unix-socket SOCK http://rex/llms.txt` (526 KB: handshakes, close codes, every method and event) and `GET /api/help` (JSON Schemas, usable for code generation). Fetch both again at each Rex upgrade.

## 1. What still holds from 1.0.1, and what changed

| Topic | 1.1.0-preview.4 | |
| --- | --- | --- |
| Control `GET /api/control`, `rex.control.v1`, JSON text | Same | P |
| Data `GET /api/data`, `rex.data.terminal.v1` | Same | P |
| Data HELLO `0x01` + 16 ticket bytes (base64url-decoded) | Same | P |
| First stream bytes `GHOSTSNP`, then raw VT + `ESC _ rex1;NONCE;JSON ESC \` | Same | P |
| Nonce = bytes 24..32 of the WELCOME, u64 LE | Same | P |
| Resize arrives in-band; close code `4000 block closed` | Same | P |
| `block.event` mouse dropped the **left** button | **Works now** (press, drag, release) | P |
| Hello has no revision | **Send `api_revision: 69`**. Left out means revision 0 and old message shapes | P |
| Only the terminal block has a view | `ui: ["terminal"]` blocks, some from plugins | P |
| In-band messages | `resize`, `theme`, `child_exited` | P |

At revision 31 the view leaves out `ui` and `drop`, and `session.open_items` (needs 59) and `server.plugin_restart` (needs 44) fail with `revision_too_low` (P). I did not list every change between 31 and 69.

## 2. Control connection

```json
> {"type":"hello","api_revision":69,"client":{"kind":"app","platform":"linux","name":"dinorex","version":"0.1.0"}}
< {"type":"welcome","protocol":"rex.control.v1","limits":{"max_message_bytes":1048576},
   "client":{"id":"client:…","reconnect_token":"…"},"features":["device_policy"],"api_revision":69,"api_server_revision":69}
> {"type":"request","id":"r1","method":"session.view","payload":{"session_id":"session:…"}}
< {"type":"response","id":"r1","seq":4,"payload":{…}}          // or "error":{"code","message","status"}
< {"type":"event","seq":5,"payload":{"type":"session_event","payload":{"session_id":"…","event":{"type":"…","payload":{…}}}}}
```

| Rule | |
| --- | --- |
| Hello within 5 s, text, under 512 bytes. Otherwise: socket dropped, or close 1002 / 1003 (binary) | P/D |
| Use `kind: "app"`. A `cli` client was not sent the `rex.ui` prompt | P |
| The arguments field is `payload`. A wrong name is ignored silently | P |
| `permessage-deflate` is optional on control, never used on data | P/D |
| The server pings after 120 s idle (P), closes after 3 missed pongs (D). Ping it too | P/D |
| More than 8 MiB of unread events: close 1008. Read again from scratch | D |
| Responses can arrive out of order. Keys, focus and layout methods run in order; **block methods do not** | D |

**Reconnect** (P): put `reconnect_token` at the top level of the hello, within 60 s. Same client ID, `resumed: true`, sessions still attached, owned blocks given back (`reason: restore`). The token changes at each welcome. Missed events are lost, so call `session.view` again.

**Server restart** (P): data closes with 1001 `data provider canceled`. Tokens are refused. Session and block IDs survive; the view `revision` jumps (1 → 2000000001).

## 3. Data connection

| Message | Bytes | |
| --- | --- | --- |
| HELLO | `01` + ticket(16) | P |
| RESUME | `02` + reconnect token(16) + stream bytes received, u64 LE | P |
| WELCOME | `81` + token(16) + `000000` + resume window ms u32 LE (60000) + nonce u64 LE | P |
| REJECT | `82` + reason: 01 bad ticket, 02 this client already streams this block, 03 not available, 05 malformed, 06 server failed, 07 wrong subprotocol | P for 01 02 05 07, D for others |

1. Attach with `session.attach` or `session.bootstrap` (`attach_all` is not enough, D).
2. `data.connect {session_id, block_id, data_ref_id:"terminal", subprotocol:"rex.data.terminal.v1"}` gives a ticket: one use, 60 s. `session.bootstrap` can return tickets for all visible blocks through `data_tickets` (max 8 kinds).
3. After WELCOME, join the binary messages (max 64 KiB each). Boundaries mean nothing.

RESUME needs no ticket and no control connection. It replays only the missed bytes, keeps the nonce and sends no new snapshot (P). The byte count must be exact (D).

| Close | Do |
| --- | --- |
| 4000 `block closed` | Stop. The server closes a block when its program ends, except one that fails in its first moments (0.1 s stays, 0.4 s does not, P). The last output can be missing then |
| 1013 | New ticket (D) |
| 1001, or dropped | RESUME, else new ticket |
| 1008 `data provider unavailable` | Wrong `data_ref_id` for this block (P) |
| 4006 `data stream broke a rule` | Not the owner, or wrong content (P, not documented) |

**Snapshot framing** (P): 10-byte envelope (`GHOSTSNP` + version u16), then records `tag u16, length u32, crc u32, payload`. Tag 6 ended every snapshot seen. A 697 KB snapshot came in 11 messages. Images are inside: a 64x64 PNG on screen added tag 8 and tag 9 (16402 bytes, about 64·64·4). Check that the pinned `ghostty-vt` restores tags 8 and 9.

**In-band JSON** (P):

```json
{"type":"resize","cols":91,"rows":27,"cell_width_px":9,"cell_height_px":18,"owner":"client:…"}
{"type":"theme","foreground":"d6deeb","background":"011627","cursor":"80a4c2","palette":["1=ff0000"]}
{"type":"child_exited","exit_code":3}
```

Skip any message with another nonce: a program printed it (P).

## 4. Block types

**Rule: if `ui` contains `terminal`, draw it as a terminal.** Do not test the flavor name.

| Flavor | `ui` | Data ref / subprotocol | What the client needs | `Needs::` | Works as a plain terminal |
| --- | --- | --- | --- | --- | --- |
| `terminal.shell` | terminal | `terminal` / `rex.data.terminal.v1` | Nothing more | `Terminal` | **Yes** |
| `fs.browser` | terminal | same | For the mouse: `drag` out, `drop_on` in | `Terminal` | **Yes** |
| `viewer.file` | terminal | same | Kitty images; `drop_on` | `Terminal` | **Yes** |
| Plugin or Lua (`rex.block_type`) | terminal | same | Show `availability` when it is down | `Terminal` | **Yes** |
| `onboarding.onboarding` | none | none | **A native screen**: `state`, `set_step`, event `step_changed` | `Welcome` | No |
| `fs.fs` | none | `upload:UUID`, `download:UUID` / `rex.data.bytes.v1` | `Rex::upload`, `download`, `read_file`, `write_file` | `Files` | No window |
| `tunnel.dial`, `tunnel.listen` | none | `conn:…` / `rex.data.bytes.v1` | `Rex::open_tunnel` | `Tunnel` | No window |
| `audio.microphone` | none | `audio` / `rex.data.audio.microphone.pcm16k.v1` | `Rex::microphone` | `Microphone` | No window |
| `audio.speaker` | none | `audio` / `rex.data.audio.speaker.pcm48k.stereo.v1` | `Rex::speaker` | `Speaker` | No window |

All of this is P. `State::catalog` has the live list (`block_creator.list`), with the actions and the default keys of each type.

- `block_creators_changed {generation}` says that the list changed. The generation starts again with the server (P).
- A changed plugin file needs `server.plugin_restart`; a changed `init.lua` needs `server.config_reload` (P).
- After a restart, the server lists a plugin with the title it had the first time (P).
- A block drawn by the server starts to run when a client opens its stream. Before, its actions fail with `conflict` (P).
- An action is `method.action`, or one of `method.actions` with fixed `args`. Its full name is `CREATOR.NAME` (P).
- `resize`, `set_theme`, `size`, `modes`, `write`, `format` work on all terminal-UI blocks, even though the API lists them only for the shell (P).
- Images are Kitty graphics with Unicode placeholders: `a=T,f=100,t=d,i=2,U=1,c=60,r=18` (P). No sixel seen.
- Key hints and text fields are drawn in the grid by the block. The `shortcuts` method returns the same list as JSON for a native menu (P).

### Input

| Input | Call | |
| --- | --- | --- |
| Key | `client.key {session_id, block_id, key, prefix?}`. Lua bindings first, then the block. `handled: true` = Lua took it | P |
| Key, no Lua | `block.event {event:{type:"key", payload:KEY}}` | P |
| Paste | `{type:"paste", payload:{text}}`. The server adds the bracketed-paste markers | P |
| Mouse | `{type:"mouse", payload:{action:"press|motion|release", button:"left|middle|right", x, y, mods}}`, 0-based cells | P |
| Wheel | `{type:"wheel", payload:{x, y, delta_x, delta_y, mods}}`, negative = up | P |
| Focus | `{type:"focus", payload:{action:"in|out"}}` | P |

```json
KEY = {"key":"key_c","mods":"ctrl","consumed_mods":"","text":"","unshifted_codepoint":99,"composing":false,"action":"press"}
```

- The server encodes keys and mouse for the program's current modes. No local encoder is needed (P).
- Mouse and wheel payloads have no published schema. Wrong fields are accepted silently (P).
- Mouse also takes `pixel: {x, y}`, whole numbers. A move without a button leaves `button` out. `mods` takes `+` or `,` (P).
- One wheel event gives one mouse report, whatever its delta (P).
- Text without a key (input method, dead key): a `key` event with `key: "unidentified"` and the text (P).
- A program that asks for the clipboard (OSC 52 with `?`): the question comes as is in the stream and the server does not answer. The client sends the answer with the block method `write {data}` (P).
- Without mouse reporting, the **server** also selects: left drag sends `selection_copied` with the text, a click on a link sends `url_clicked`. The stream carries no highlight, so the client draws it (P).

### Drag and drop (P)

| Step | Call |
| --- | --- |
| Drag out (view has `drag: true`) | `drag {at:{x,y}}` returns `items[]` with `kind, name, path, ref`. The `ref` opens a `bytes.v1` stream holding a **tar** |
| Drop, file on the same machine (`host_id` equal) | `drop {at?, items:[{kind:"file", name, path}]}` returns `{}`: done |
| Drop, file from elsewhere | Same without `path`; returns `send:[{item, ref}]`. Send a **tar** on that ref (raw bytes close with 4006) |
| Drop text | `items:[{kind:"data", mime:"text/plain", data:BASE64}]` |
| Large paste | A `paste` event holds up to 1 MB. Above, drop one `text/plain` item without `data`, then send it as a tar on the returned ref. Above 2 MB the server answers `refused` |

### Plugin blocks (P)

- Declared in `init.lua`: `rex.plugin{ name = "lab", module = "lab" }`. Example: `protocol/plugin/lab.lua`. Rex does not document `rex.block_type` or `rex.tui`.
- `self:input{}` draws inside the grid and sends no client prompt. `self:copy()` sends `clipboard_written`.
- On restart the data stream stays open. `block_availability_changed` goes `plugin_restarting` → `restoring` → empty. Keep the pane and show `availability.message`.

## 5. `rex.data.bytes.v1` (undocumented framing, seen through a proxy, then redone in Python) — P

Binary messages of raw bytes both ways. **An empty message means "end of my input"** (half-close). Success ends with close 1000. Same HELLO and WELCOME as the terminal stream.

| Use | Flow |
| --- | --- |
| Upload | `upload_begin {ref:"upload:UUID", path, roots, entries, size}` → ticket → send tar → empty message → wait for 1000 |
| Download | `download_begin {ref:"download:UUID", paths}` → ticket → read tar until the empty message |
| `tunnel.dial` (ssh -L) | We listen. For each connection: `data.connect` with a new `conn:RANDOM` ref |
| `tunnel.listen` (ssh -R) | Event `connection_requested {ref, peer, client}` → `data.connect` with that ref → we connect the target |

- Only the block's **owner** may open tunnel streams; others get 4006 (P).
- These blocks are made with `session.new_block`, so they stay detached: list them with `session.list_blocks` (`placement: "detached"`), not `session.view` (P).
- **No resume**: a cut stream cannot go on. Start the copy again (P). A data stream does survive the loss of the control connection.

### Files (P)

| Case | What the server does |
| --- | --- |
| Upload over an existing file | **Replaces it without a word**. Folders are merged. So the client drops the files on a hidden `fs.browser`, which numbers them (`a 2.txt`) |
| Cut or cancelled upload | Nothing stays: it writes in a hidden folder first |
| Path in the tar that is absolute, has `..`, or goes through a link | Refused, 4006. Also for hard links. A fifo is skipped |
| Disk almost full | `too_large`: 2 GB must stay free |
| `path` of a download | A **pattern** when it has `*`, `?` or `[`: then put `\` before these three and before `\`. Any other path is read as it is, `{`, `]` and `\` too: an escape there gives `not_found`. A folder needs `recursive`. A link at the top is followed |
| Names in a download | The last part of each path. Two paths with the same one give `bad_request`. `~` gives the real name of the home folder |
| `size` and `entries` of a download | Exact: a file that grows meanwhile is cut at the size that was said, and new files are left out |
| Many copies | 16 can wait per block, then `conflict` |
| Many small files | About 5 ms each on the server's side, with the `rex` command too |

`list_dir` exists on terminal blocks only. It gives names and kinds, no sizes.

### Drops (P)

- They work on `fs.browser`, `terminal` and `viewer`. The server picks the folder, never replaces a file, quotes the paths and types them once, when all items are there.
- At a shell prompt, the files go to the shell's folder. In front of a program, they go to a folder of the server, with 100 MB per file (`too_large`). Text: 2 MB.
- `data` items are for text. Send a picture as a `file`.
- At most 4096 items. The refs are given up after about 60 s without any activity.
- The names that the server chose are not told.

### Tunnels (P)

- TCP and Unix sockets, plus the SSH agent (`ssh_agent: true`). No UDP.
- `listen`: 127.0.0.1 unless `address` says more; port 0 takes a free one, and `info` says which. It is another one after a restart of the server. A busy port gives `conflict`.
- Each direction ends alone (empty message ↔ FIN). After both, 1000. A reset, a refusal or an unknown host gives 1001; a stream that we cut gives a reset on the other side.
- About 8 MB wait in the server when one side does not read, then the other side waits too.
- 64 connections can wait for our answer to `connection_requested`.
- The block outlives a lost connection, and a client that crashed. Take it again with `own_block`.

### Audio (P)

| | Microphone | Speaker |
| --- | --- | --- |
| We | send | receive |
| Format | 16 kHz, mono, s16le | 48 kHz, stereo, s16le |
| Messages | 640 bytes = 20 ms | up to 3840 bytes = 20 ms, only while something plays |
| End | empty message, then 1000 | empty message from us, then 1000 |

- Flow: find the block with `session.list_blocks`, or make it; `own_block take`; wait for `ready` in `status`; `data.connect` with the ref `audio`; at the end `disown_block`.
- `status_changed`: `listening` = a program records, `playing` = a program plays (left out when false), `problems[].message` is for people.
- When another client takes the block, the stream closes with 4257.
- On Linux the server makes the devices `rex_microphone` and `rex_speaker` with `pactl`, and makes them the default ones while a client is connected. Our own stream went to `rex_speaker` even with another target. **With the client on the same computer, that is a loop**: `rex-client` refuses it.
- The server looks for PipeWire when it starts.

## 6. Window, tab and pane model

Start with `session.bootstrap {event_scope:"session", attach_session_ids:[…], data_tickets:[…]}` (P).

```json
{"revision":1,"label":"ui","active_window_id":"window:…","windows":[{"window_id":"window:…","focused_block_id":"block:…",
 "zoomed_block_id":null,"tiled_zoomed_block_id":null,
 "layers":[{"layer_id":"layer:…","kind":"tiled","bounds":[0,0,1,1],
   "layout":{"rect":[0,0,1,1],"split":{"split_id":"split:…","direction":"horizontal","ratio":0.3,
     "before":{"rect":[0,0,0.3,1],"block_id":"block:…"},"after":{"rect":[0.3,0,0.7,1],"split":{…}}}},
   "blocks":[{"block_id":"block:…","label":"shell","flavor":"…","host_id":"…","ui":["terminal"],"drop":["file"]}]}]}]}
```

| Point | |
| --- | --- |
| Window = tab. `layers[0]` is tiled, the rest float, back to front | P/D |
| `rect` and `bounds` are fractions of the **window**. `horizontal` = side by side | P/D |
| Zoom: if `zoomed_block_id == tiled_zoomed_block_id`, draw it behind the floating layers, else in front | D (fields P) |
| A minimized layer has `state:"minimized"`: do not draw it | P |
| Creating uses `{"block":{flavor,options}}` or `{"split":{direction,ratio,before,after}}` | P |
| Active window and focus belong to the session, so all its clients share them | D |

**Staying live**: `session_view_changed` carries only a `revision`. If it is higher than ours, call `session.view` (P). Titles, folders and status come as `block_event`.

**Ownership and size** (P)

1. A block's creator owns it. On focus, call `session.own_block {block_ids, mode:"take"}`.
2. Send `resize` with columns, rows and cell pixels. The server remembers one size per client and applies the owner's.
3. When the owner leaves or disowns, the block goes to the previous client and takes its size. `set_theme` follows the same rule (D).
4. Resize the local terminal only when the in-band `resize` arrives. Reading a stream needs no ownership.

**Order and closing** (P, `crates/rex-client/tests/live`)

- Labels, `session.move`, `session.destroy`, `resize_pane` and all block methods are not in the ordered list: wait for the answer before the next one that depends on it.
- A client that closes its connection cancels its calls still running on the server. Wait for the answers first.
- After a close, focus goes to the pane of that window used last.
- A terminal closes by itself when its program ends with code 0. With another code it stays.
- `idempotency_key` works across a dropped connection: the same key gives the first answer again.

**Undo close** (P): `block.close {undoable_for_secs:30}`, then `client.undo_close`. Reopen the data stream after (D).
`block_closed` only comes when that time is over; a session closed this way never sends it (D).

**After a reconnect**: the OSC 9;4 progress has an event but no method to read it, so it stays unknown until the next report (P). A call that was lost with the connection is not repeated by the server's resume: ask for sizes and themes again (P).

## 7. Checklist for a full client

| Feature | What to do | |
| --- | --- | --- |
| Offer actions | `client.keymap {actions, defaults, overrides}`: our actions (`kind:"client"`), our default keys, the user's recorded keys | P |
| Use the keymap | Result: `bindings` (`keys` is a list, so sequences are split), `modes`, `actions` (Lua and block, for the palette), `diagnostics`, `config.hash`. Sequences and modes are **our** job | P |
| Refresh it | On `keymap_changed` with another hash, on `block_creators_changed`, after reconnect | D |
| Lua key | Binding `client.key.forward` → send the key with `client.key` | P |
| Lua or block action | `client.action {action, args, origin:"palette", session_id}`. Also perform the returned `client_actions` (D) | P |
| Be driven by others | Event `client_perform_requested {call_id, action, args}` → `client.reply {call_id, result}` or `error.code` `not_supported` / `refused` | P |
| Prompts | Event `client_prompt_requested`, `prompt.kind` `input` or `pick` → reply `{"text":…}`, `{"ids":[…]}` or `{"cancelled":true}`. A bad answer leaves it open | P |
| End a prompt | Event `client_prompt_ended` → close it | D |
| Calls to another server | Event `client_call_requested` → call it, then `client.reply` | D |
| Theme | `set_theme {foreground, background, cursor, palette, scheme}` per block | P |
| Clipboard out | `clipboard_written`, `selection_copied`. No `text`: read with `clipboard_read` / `blob_read` | P (large case D) |
| Program status | `program_status_changed {id, record:{state,msg,…}}`, `program_status_removed`; first read with `program_status` | P |
| Other terminal events | `title_changed`, `pwd_changed`, `bell`, `desktop_notification`, `progress_report`, `process_changed`, `url_clicked` (P); `ports_changed` (D) | |

```json
{"type":"client_prompt_requested","payload":{"call_id":"2","action":"ask","prompt":{"kind":"pick","title":"Fruit",
 "items":[{"id":"Apple","title":"Apple"},{"id":"b","title":"Banana","icon":"star"}]},"timeout_ms":300000}}
```

`block_event` names have no prefix. `clipboard_written` also comes from `com.superlogical.fs` and from plugins, so match on the name, not on `creator_name` (P).

## 8. Unknown

1. **Audio**: only heard on a PipeWire without devices. The real delay between two computers, and other servers than Linux, are not tested. The server does not say how much sound it keeps waiting.
2. **`fs.rename` without a name**: the docs say `client.action` makes the block ask. It returned `bad_request`. The `r` key works and asks inside the grid.
3. A prompt sent by a block (`session.prompt`) was never triggered. Same event as `rex.ui`, plus `block_id` (D).
4. Whether `ghostty-vt` restores images from a snapshot. Not tested here.
5. Input methods (`composing: true`) not tested.
6. Remote access (Tailscale, pairing, `carriers` such as quic) not tested. Only the Unix socket was.
7. The onboarding steps have no published list: `step` is free text and starts empty.
8. `GHOSTSNP` is Ghostty's format: its version must match the crate we pin.

## 9. Run the scripts

```sh
export LAB=/some/private/dir          # short path: Unix sockets are limited to about 107 bytes
cd docs/research/protocol && mkdir -p $LAB/files/sub $LAB/up && cp plugin/*.lua $LAB/
./server.sh start && python3 03_data.py ; ./server.sh stop
```

`04`, `05`, `09` and `12` also read `hello.txt`, `long.txt`, `t.csv` and `pic.png` in `$LAB/files`. `11` reads `$LAB/help.json` (`/api/help`). `tap.py SOCK LOG` is a logging proxy for our own `rex` CLI. `sound.sh start` gives the lab a PipeWire without devices: run it before `server.sh start`.
