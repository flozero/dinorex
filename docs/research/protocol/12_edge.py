"""Plugin restart seen by a client, images inside the snapshot, plain click on a link."""
import json, struct, subprocess, os
from rexc import *
from importlib import import_module
c = Control("edge")
def tags(b):
    o, out = 10, []
    while o + 10 <= len(b) and b[o:o + 7] != b"\x1b_rex1;":
        t, n, _ = struct.unpack_from("<HII", b, o); out.append((t, n)); o += 10 + n
    return out
print("--- images in the snapshot")
for f in ("hello.txt", "pic.png"):
    sid, bid = terminal_session(c, "img", "com.superlogical.viewer.file", {"path": LAB + "/files/" + f}); d = Data(c.ticket(sid, bid)); d.bytes(1); d.ws.close(); time.sleep(0.2)
    d = Data(c.ticket(sid, bid)); print(f, "records (tag, length)", tags(d.bytes(0.8)))
print("--- plain click on a link")
sid, bid = terminal_session(c, "u", options={"command": ["sh", "-c", "printf '\\033]8;;https://example.org\\033\\\\link\\033]8;;\\033\\\\'; sleep 60"], "shell": "/bin/sh"}); time.sleep(0.5); c.drain(0)
for a in ("press", "release"): c.call("block.event", {"session_id": sid, "block_id": bid, "event": {"type": "mouse", "payload": {"action": a, "button": "left", "x": 1, "y": 0, "mods": ""}}})
print([e["payload"]["payload"]["event"]["payload"].get("name") for e in c.drain(0.5)])
print("--- plugin restart")
sid, bid = terminal_session(c, "pl", "com.dinorex.lab.hello"); d = Data(c.ticket(sid, bid)); d.bytes(0.6); c.drain(0)
print("restart:", c.try_call("server.plugin_restart", {"name": "lab"}))
b = d.bytes(2.5); print("old stream got", len(b), "close", d.ws.close_code)
for e in c.drain(0.3):
    p = e["payload"]["payload"]; i = p.get("event", p); print("  ", i.get("type", e["payload"]["type"]), json.dumps(i.get("payload", i))[:300])
if d.ws.close_code: d = Data(c.ticket(sid, bid)); print("new ticket works:", hex(d.reply[0]), d.bytes(0.6)[:8])
