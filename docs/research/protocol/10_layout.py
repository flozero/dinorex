"""Windows, splits, layers, zoom, ownership between two clients, bootstrap tickets, undo, reconnect, events."""
import json
from rexc import *
a = Control("A"); b = Control("B")
def ev(c, l):
    out = []
    for e in c.drain(0.3):
        p = e["payload"]["payload"]; i = p.get("event", {"type": e["payload"]["type"], "payload": p}); x = i["payload"]
        out.append(i["type"] + (":" + x["name"] if "name" in x else "") + str({k: v[-6:] if isinstance(v, str) else v for k, v in x.items() if k in ("owner", "previous", "reason", "revision", "connection_state")}))
    print(f"   events {l}:", out)
SH = {"block": {"flavor": T + ".shell", "options": {"command": ["cat"]}}}
r = a.call("session.create", {"label": "ui", "initial_windows": [{"layout": {"split": {"direction": "horizontal", "ratio": 0.3, "before": SH, "after": {"split": {"direction": "vertical", "before": SH, "after": SH}}}}}]})
sid = r["session_id"]; w = r["initial_windows"][0]; b1, b2, b3 = w["block_ids"]
boot = a.call("session.bootstrap", {"event_scope": "session", "attach_session_ids": [sid], "data_tickets": [{"creator_name": T, "data_ref_id": "terminal", "subprotocol": TERMINAL}]})
print("bootstrap keys", list(boot), "tickets", len(boot["data_tickets"]), boot["data_tickets"][0].keys())
view = lambda: a.call("session.view", {"session_id": sid}); S = {"session_id": sid}
print(json.dumps(view(), indent=1)); a.drain(0)
print("split:", a.call("session.new_split", {**S, "anchor_id": b1, "direction": "vertical", "side": "after", "layout": SH, "focus": True})); ev(a, "A")
print("resize_pane:", a.call("session.resize_pane", {**S, "direction": "horizontal", "before_block_id": b1, "after_block_id": b2, "ratio": 0.6})); ev(a, "A")
L = a.call("session.new_layer", {**S, "bounds": [0.1, 0.1, 0.5, 0.5], "layout": SH, "focus": True}); print("layer", L)
print("zoom tiled:", a.call("session.zoom_block", {**S, "block_id": b2, "zoom": True}))
v = view()["windows"][0]; print("zoomed", v.get("zoomed_block_id") == b2, "tiled_zoomed", v.get("tiled_zoomed_block_id") == b2, "layers", [(l["kind"], l["bounds"], l.get("state")) for l in v["layers"]])
print("split rect after resize", v["layers"][0]["layout"]["split"]["ratio"], [x["rect"] for x in (v["layers"][0]["layout"]["split"]["before"], v["layers"][0]["layout"]["split"]["after"])])
a.call("session.set_layer_state", {**S, "layer_id": L["layer_id"], "state": "minimized"}); print("minimized:", view()["windows"][0]["layers"][1].get("state")); a.drain(0)

print("--- ownership and size")
rz = lambda c, n: c.try_call("block.method", {**S, "block_id": b1, "method": "resize", "args": {"columns": n, "rows": 20, "cell_width_px": 8, "cell_height_px": 16}})
size = lambda: (lambda s: (s["columns"], (s["owner"] or "none")[-6:], [(x["client_id"][-6:], x["columns"]) for x in s["desired"]]))(a.call("block.method", {**S, "block_id": b1, "method": "size"}))
A, Bi = a.hello["client"]["id"][-6:], b.hello["client"]["id"][-6:]; print("A", A, "B", Bi)
b.call("session.attach", S); a.call("session.own_block", {**S, "block_ids": [b1], "mode": "take"}); rz(a, 100); rz(b, 50); print("A owns:", size())
b.call("session.own_block", {**S, "block_ids": [b1], "mode": "take"}); time.sleep(0.2); print("B takes:", size()); ev(a, "A")
b.call("session.disown_block", {**S, "block_ids": [b1]}); time.sleep(0.2); print("B disowns:", size()); ev(a, "A")
b.call("session.own_block", {**S, "block_ids": [b1], "mode": "take"}); b.ws.s.shutdown(2); time.sleep(0.5); print("B drops:", size()); ev(a, "A")
b2c = Control("B", reconnect_token=b.hello["client"]["reconnect_token"]); time.sleep(0.4); print("B resumed", b2c.hello["client"].get("resumed"), "same id", b2c.hello["client"]["id"][-6:] == Bi, "still attached:", "ERROR" not in b2c.try_call("session.own_block", {**S, "block_ids": [b1], "mode": "request"}), size()); ev(a, "A"); 
old = Control("B", reconnect_token=b.hello["client"]["reconnect_token"]); print("old token resumed:", old.hello["client"].get("resumed"))

print("--- undo close, focus, detach")
a.call("block.close", {**S, "block_id": b3, "undoable_for_secs": 30}); print("gone", b3 not in json.dumps(view())); print("undo", a.call("client.undo_close")); print("back", b3 in json.dumps(view()))
a.drain(0.2); print("focus_direction", a.try_call("session.focus_direction", {**S, "direction": "left"})); ev(a, "A")
a.call("session.detach_block", {**S, "block_id": b3}); print("detached:", [(x["block_id"] == b3, x["placement"]) for x in a.call("session.list_blocks", S)["blocks"]][:6]); ev(a, "A")
print("move back:", a.call("session.move_block", {**S, "block_id": b3, "anchor_block_id": b2, "direction": "horizontal", "side": "after"})); ev(a, "A")
print("ownership of a data stream: B without ownership can read:", Data(b2c.ticket(sid, b2)).reply[0] == 0x81)
