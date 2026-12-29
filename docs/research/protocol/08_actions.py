"""keymap, client.action, rex.ui prompts, client.perform/reply, client.key on a Lua binding, plugin prompts from fs.rename."""
import json
from rexc import *
import threading
c = Control("app"); other = Control("other", kind="cli")
sid, bid = terminal_session(c, "act")
km = c.call("client.keymap", {"actions": [{"name": "pane.split", "kind": "client", "title": "Split Pane"}, {"name": "tab.new", "kind": "client", "title": "New Tab"}],
     "defaults": [{"name": "dinorex", "bindings": [{"keys": ["ctrl+shift+c"], "action": "clipboard.copy"}, {"keys": ["ctrl+d"], "action": "pane.split"}]}],
     "overrides": [{"name": "settings", "bindings": [], "removals": [{"keys": ["ctrl+d"]}]}]})
print("keymap keys", list(km), "\\nbindings", json.dumps(km["bindings"]), "\\nmodes", km.get("modes"), "\\nsettings", json.dumps(km.get("settings"))[:900], "\\nconfig", km["config"])
print("diagnostics", json.dumps(km["diagnostics"])[:900]); print("actions", len(km["actions"]), json.dumps([a for a in km["actions"] if a["kind"] == "lua"]), json.dumps([a for a in km["actions"] if a["name"].endswith("fs.rename")])[:700])
print("--- client.key on a Lua binding"); print(c.call("client.key", {"session_id": sid, "block_id": bid, "key": key("key_y", "", "ctrl")}), c.call("client.key", {"session_id": sid, "block_id": bid, "key": key("key_a", "a")}))
print("--- prompts"); c.drain(0.2)
r = c.send_req("client.action", {"action": "ask", "session_id": sid, "origin": "palette"})
ispr = lambda e: e["payload"]["type"] == "client_prompt_requested"
p = c.wait_event(ispr); print(json.dumps(p["payload"])); P = lambda p: p["payload"]["payload"]["call_id"]
print("other (kind cli) also asked:", bool(other.wait_event(ispr, 0.5)))
print("bad answer:", c.try_call("client.reply", {"call_id": P(p), "result": {"ids": ["x"]}})); print("reply:", c.call("client.reply", {"call_id": P(p), "result": {"text": "dev"}}))
p = c.wait_event(ispr); print(json.dumps(p["payload"])); print("bad id:", c.try_call("client.reply", {"call_id": P(p), "result": {"ids": ["zzz"]}})); c.call("client.reply", {"call_id": P(p), "result": {"ids": ["b"]}})
print("action result", c.wait_req(r))
print("--- client.perform from another client")
r = other.send_req("client.perform", {"client_id": c.hello["client"]["id"], "action": "pane.split", "args": {"direction": "right"}, "session_id": sid})
p = c.wait_event(lambda e: e["payload"]["type"] == "client_perform_requested"); print(json.dumps(p["payload"])[:700]); c.call("client.reply", {"call_id": P(p), "result": {"done": True}}); print("perform result", other.wait_req(r))
print("undeclared:", other.try_call("client.perform", {"client_id": c.hello["client"]["id"], "action": "nope.x"}))
print("client own action via client.action:", c.try_call("client.action", {"action": "pane.split", "session_id": sid}))
print("--- block action asking for its argument (fs.rename without name)")
s2, b2 = terminal_session(c, "fs", "com.superlogical.fs.browser", {"working_dir": LAB + "/files"}); c.drain(0.5)
print(c.try_call("client.action", {"action": "com.superlogical.fs.rename", "session_id": s2, "block_id": b2})); p = c.wait_event(ispr, 1); print("prompt event:", json.dumps(p)[:900] if p else None)
print(c.call("block.method", {"session_id": s2, "block_id": b2, "method": "format"})["content"].rstrip()[-200:])
if p: c.call("client.reply", {"call_id": P(p), "result": {"cancelled": True}})
