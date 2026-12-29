"""Keyboard, mouse, wheel, paste, focus, clipboard, drag and drop, prompts and images on the UI blocks (fs.browser, viewer.file)."""
import json, re, sys
from rexc import *
from importlib import import_module
B = import_module("04_blocks"); c = B.c; F = LAB + "/files"; text = B.text

def openb(flavor, opts):
    sid, bid = terminal_session(c, "in", flavor, opts); d = Data(c.ticket(sid, bid))
    c.call("block.method", {"session_id": sid, "block_id": bid, "method": "resize", "args": {"columns": 80, "rows": 14, "cell_width_px": 10, "cell_height_px": 20}})
    d.bytes(0.6); c.drain(0)
    ev = lambda t, p: c.try_call("block.event", {"session_id": sid, "block_id": bid, "event": {"type": t, "payload": p}})
    me = lambda m, a=None: c.try_call("block.method", {"session_id": sid, "block_id": bid, "method": m, "args": a or {}})
    return sid, bid, d, ev, me
def events():
    for e in c.drain(0.3):
        p = e["payload"]["payload"]; i = p.get("event", p)
        if i.get("type") == "block_event": print("     EVENT", i["payload"]["creator_name"], i["payload"]["name"], json.dumps(i["payload"].get("payload"))[:250])
        else: print("     EVENT", e["payload"]["type"], json.dumps(i)[:400])
sel = lambda me: [i.get("name") or i.get("path") for i in (me("selected").get("items") or [])]

sid, bid, d, ev, me = openb("com.superlogical.fs.browser", {"working_dir": F})
print("selected", sel(me))
print("key j via block.event", ev("key", key("key_j", "j")), sel(me))
print("key j via client.key ", c.try_call("client.key", {"session_id": sid, "block_id": bid, "key": key("key_j", "j")}), sel(me))
print("key up               ", ev("key", key("arrow_up")), sel(me))
M = {"button": "left", "x": 4, "y": 4, "mods": ""}
print("mouse press ", ev("mouse", {"action": "press", **M})); print("mouse release", ev("mouse", {"action": "release", **M}), sel(me))
print("wheel", ev("wheel", {"x": 4, "y": 4, "delta_x": 0, "delta_y": 1, "mods": ""}), sel(me))
print("wheel -", ev("wheel", {"x": 4, "y": 4, "delta_x": 0, "delta_y": -1, "mods": ""}), sel(me))
print("focus out/in", ev("focus", {"action": "out"}), ev("focus", {"action": "in"}))
print("mouse missing fields:", ev("mouse", {"zz": 1})); print("wheel missing:", ev("wheel", {})); print("unknown event:", ev("drop", {}))
print("copy path (y)", ev("key", key("key_y", "y"))); events()
print("drag at 4,2", json.dumps(me("drag", {"at": {"x": 4, "y": 2}}))[:500])
print("shortcuts", json.dumps(me("shortcuts"))[:700])
print("filter '/' then paste 'lo'"); ev("key", key("slash", "/", cp=47)); print(ev("paste", {"text": "lo"})); print(text(d.bytes(0.6))[-400:])
ev("key", key("escape")); events()
print("--- enter opens the file in another block"); me("go_to", {"path": F}); time.sleep(.3); me("select_last"); print(sel(me), ev("key", key("enter", "\r"))); time.sleep(0.5); events()
sid, bid, d, ev, me = openb("com.superlogical.viewer.file", {"path": F + "/pic.png"})
d2 = d; ev("key", key("key_r", "R", "shift")); me("resize", {"columns": 60, "rows": 20, "cell_width_px": 10, "cell_height_px": 20})
b = d.bytes(1.5); g = re.findall(rb"\x1b_G([^;]*);?(.{0,40})", b, re.S); print("--- viewer image: kitty graphics commands", len(g), g[:4], "| sixel", b"\x1bP" in b, len(b))
print(text(b)[:500])
s = Data  # snapshot of a block that already shows an image
d.ws.close(); time.sleep(.2); d = Data(c.ticket(sid, bid)); b = d.bytes(1); print("snapshot with image", len(b), b[:10], "kitty in tail:", b"\x1b_G" in b)
