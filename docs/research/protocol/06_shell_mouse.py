"""block.event on a shell block: key encoding, mouse reporting, server-side selection, paste, focus."""
import json
from rexc import *
c = Control("mouse")
sid, bid = terminal_session(c, "m", options={"command": ["sh", "-c", "stty raw -echo; exec cat -v"], "shell": "/bin/sh"})
d = Data(c.ticket(sid, bid)); d.bytes(0.8)
ev = lambda t, p: c.try_call("block.event", {"session_id": sid, "block_id": bid, "event": {"type": t, "payload": p}})
w = lambda s: c.call("block.method", {"session_id": sid, "block_id": bid, "method": "write", "args": {"data": s}})
def show(l, f):
    r = f(); print(f"{l:34}", r if r else "", d.bytes(0.35))
modes = lambda s: c.call("block.method", {"session_id": sid, "block_id": bid, "method": "modes"})
show("key a", lambda: ev("key", key("key_a", "a")))
show("ctrl+c key", lambda: ev("key", key("key_c", "", "ctrl")))
show("arrow up", lambda: ev("key", key("arrow_up")))
show("key release a", lambda: ev("key", key("key_a", "a", action="release")))
show("alt+x", lambda: ev("key", key("key_x", "x", "alt")))
show("e acute (text only)", lambda: ev("key", {"key": "unidentified", "mods": "", "consumed_mods": "", "text": "é", "unshifted_codepoint": 0, "composing": False, "action": "press"}))
show("paste", lambda: ev("paste", {"text": "x\ny"}))
# the program output switches modes: a second shell writes the escapes
c.call("session.destroy", {"session_id": sid})
sid, bid = terminal_session(c, "m2", options={"command": ["sh", "-c", "stty raw -echo; printf 'hello world\\r\\n\\033[?1000h\\033[?1002h\\033[?1006h\\033[?2004h\\033[?1004h'; exec cat -v"], "shell": "/bin/sh"})
d = Data(c.ticket(sid, bid)); d.bytes(0.8)
for b in ("left", "middle", "right"):
    for a in ("press", "motion", "release"):
        show(f"mouse {b} {a}", lambda: ev("mouse", {"action": a, "button": b, "x": 3, "y": 2 + (a != "press"), "mods": ""}))
show("wheel up (delta_y -1)", lambda: ev("wheel", {"x": 3, "y": 2, "delta_x": 0, "delta_y": -1, "mods": ""}))
show("wheel down (delta_y 1)", lambda: ev("wheel", {"x": 3, "y": 2, "delta_x": 0, "delta_y": 1, "mods": ""}))
show("shift press left", lambda: ev("mouse", {"action": "press", "button": "left", "x": 0, "y": 0, "mods": "shift"}))
show("paste bracketed", lambda: ev("paste", {"text": "x\ny"}))
show("focus out", lambda: ev("focus", {"action": "out"})); show("focus in", lambda: ev("focus", {"action": "in"}))
c.call("session.destroy", {"session_id": sid})
print("--- selection, no mouse mode")
sid, bid = terminal_session(c, "m3", options={"command": ["sh", "-c", "printf 'hello world\\r\\n\\033]8;;https://example.org\\033\\\\link\\033]8;;\\033\\\\'; sleep 60"], "shell": "/bin/sh"})
d = Data(c.ticket(sid, bid)); d.bytes(0.8); c.drain(0)
for a, x in (("press", 0), ("motion", 3), ("motion", 5), ("release", 5)): show(f"left {a} x={x}", lambda: ev("mouse", {"action": a, "button": "left", "x": x, "y": 0, "mods": ""}))
for a in ("press", "release"): show(f"click link {a}", lambda: ev("mouse", {"action": a, "button": "left", "x": 1, "y": 1, "mods": "ctrl"}))
for e in c.drain(0.5): print("EVENT", json.dumps(e["payload"]["payload"].get("event", {}).get("payload"))[:300])
