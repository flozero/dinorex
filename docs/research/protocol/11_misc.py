"""Snapshot framing, program status, OSC 52 clipboard, notifications, API revision 31 against 69, keepalive (IDLE=1), server restart (RESTART=1)."""
import base64, collections, json, os, struct, subprocess, sys
from rexc import *
c = Control("misc")
def shell(cmd, label="x"):
    return terminal_session(c, label, options={"command": ["sh", "-c", cmd], "shell": "/bin/sh"})
def walk(b):
    """10-byte envelope (magic, u16 version), then records: tag u16, length u32, crc u32, payload. Returns end offset and tags."""
    o, tags = 10, []
    while o + 10 <= len(b):
        t, n, _ = struct.unpack_from("<HII", b, o); tags.append(t); o += 10 + n
        if b[o:o + 7] == b"\x1b_rex1;": return o, tags
    return None, tags
sid, bid = shell("i=0; while [ $i -lt 6000 ]; do echo \"line $i $(printf '%0100d' $i)\"; i=$((i+1)); done; sleep 100")
time.sleep(3); d = Data(c.ticket(sid, bid)); fr = d.frames(2); b = b"".join(x for _, x in fr); o, tags = walk(b)
print("snapshot", len(b), "frames", len(fr), "max frame", max(len(x) for _, x in fr), "ends at", o, "then", b[o:o + 60] if o else None, "tags", collections.Counter(tags))
print("--- program events")
OSC = [r"\033]7501;state=working:msg=QnVpbGQ=\033\\", r"\033]52;c;" + base64.b64encode(b"from osc52").decode() + r"\033\\", r"\033]9;hello\033\\", r"\033]777;notify;Title;Body\033\\", r"\033]9;4;1;42\033\\", r"\033]0;my title\007", r"\007"]
c.drain(0); sid, bid = shell("sleep 0.5; " + "; ".join(f"printf '{o}'" for o in OSC) + "; sleep 600")
for e in c.drain(1.5):
    p = e["payload"]["payload"].get("event", {}).get("payload", {})
    if p.get("name") and p["name"] != "process_changed": print("  ", p["name"], json.dumps(p.get("payload"))[:260])
print("--- revision 31 against 69")
view = lambda cl: cl.call("session.attach", {"session_id": sid})["view"]["windows"][0]["layers"][0]["blocks"][0]
o31 = Control("old", api_revision=31); print("negotiated", o31.hello.get("api_revision"), "view block at 31", sorted(view(o31)), "at 69", sorted(view(c)))
names = [m["name"] for m in json.load(open(LAB + "/help.json"))["methods"] if m["name"].split(".")[0] in ("session", "client", "block", "target", "data", "block_creator")]
import re
o0 = Control("oldest", api_revision=0)
need = {m: re.search(r"needs API revision (\d+)", str(o0.try_call(m, {}))) for m in names}
print("   methods and the revision they need:", {m: int(x.group(1)) for m, x in need.items() if x}, "server.plugin_restart 44")
if os.environ.get("IDLE"):
    print("--- idle"); ws = WS("/api/control", CONTROL); ws.send(json.dumps({"type": "hello", "api_revision": 69})); ws.recv(5); t = time.time()
    a, _ = ws._exact(2) if not ws.s.settimeout(200) else (0, 0); print("server sent opcode", a & 15, f"after {time.time() - t:.0f}s")
if os.environ.get("RESTART"):
    print("--- restart"); tok, cid = c.hello["client"]["reconnect_token"], c.hello["client"]["id"]
    rev = c.call("session.view", {"session_id": sid})["revision"]; d = Data(c.ticket(sid, bid)); d.bytes(0.5)
    srv = os.path.dirname(os.path.abspath(__file__)) + "/server.sh"; subprocess.run([srv, "stop"]); d.bytes(3); time.sleep(1)
    print("control close", c.closed, "data close", d.ws.close_code); subprocess.run([srv, "start"])
    n = Control("misc", reconnect_token=tok); print("token accepted after restart:", n.hello["client"].get("resumed", False), n.hello["client"]["id"] == cid)
    v = n.call("session.attach", {"session_id": sid})["view"]; print("same session id, block id kept:", bid in json.dumps(v), "revision", rev, "->", v["revision"], "block", v["windows"][0]["layers"][0]["blocks"][0].get("availability"))
    r = Data.resume(d.token, d.count); print("data resume after restart", r.reply[:2].hex())
