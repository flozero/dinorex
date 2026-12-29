"""A Lua plugin block (plugin/lab.lua) seen from a client: stream, keys, mouse, paste, focus, copy, prompt."""
import json
from rexc import *
from importlib import import_module
B = import_module("04_blocks"); c = B.c; text = B.text
cr = [x for x in c.call("block_creator.list")["creators"] if x.get("plugin")]
print("creator", json.dumps(cr)[:900])
sid, bid = terminal_session(c, "p", "com.dinorex.lab.hello"); d = Data(c.ticket(sid, bid)); print("stream", d.bytes(0.6)[:8]); c.drain(0)
ev = lambda t, p: c.try_call("block.event", {"session_id": sid, "block_id": bid, "event": {"type": t, "payload": p}})
fmt = lambda: c.call("block.method", {"session_id": sid, "block_id": bid, "method": "format"})["content"].rstrip()
def show(l, r): time.sleep(0.3); print(f"-- {l}: {r}\n{fmt()}")
show("start", ""); show("key +", ev("key", key("equal", "+", "shift", cp=61)))
show("mouse", ev("mouse", {"action": "press", "button": "left", "x": 2, "y": 1, "mods": ""}))
show("wheel", ev("wheel", {"x": 2, "y": 1, "delta_x": 0, "delta_y": 1, "mods": ""}))
show("paste", ev("paste", {"text": "pasted"})); show("focus", ev("focus", {"action": "in"}))
print("copy", ev("key", key("key_c", "c"))); print([json.dumps(e["payload"]["payload"])[-250:] for e in c.drain(0.4)])
# self:input draws its own field inside the terminal: the client only forwards keys, no client prompt
show("ask (i)", c.call("client.key", {"session_id": sid, "block_id": bid, "key": key("key_i", "i")}))
print("client prompt event:", c.wait_event(lambda e: e["payload"]["type"] == "client_prompt_requested", 1))
ev("paste", {"text": "Flo"}); show("enter", ev("key", key("enter", "\r")))
