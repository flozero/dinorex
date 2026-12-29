"""What the server accepts and refuses in the control HELLO, and how reconnect works."""
import json
from rexc import *

def raw(*msgs, proto=CONTROL, n=1):
    try: ws = WS("/api/control", proto)
    except RexError as e: return "HTTP " + str(e)[:300]
    for m in msgs: ws.send(m if isinstance(m, (str, bytes)) else json.dumps(m))
    out = []
    try:
        for _ in range(n): out.append(ws.recv(3)[1].decode())
    except (EOFError, TimeoutError) as e: out.append(f"{type(e).__name__} {e}")
    return out

H = {"type": "hello", "client": {"kind": "app", "platform": "linux", "name": "lab", "version": "0"}, "api_revision": 69}
print("no subprotocol       ", raw(H, proto=None))
print("wrong subprotocol    ", raw(H, proto="rex.control.v2"))
print("no client            ", raw({"type": "hello"}))
print("unknown field        ", raw({**H, "zzz": 1}))
print("unknown client field ", raw({**H, "client": {"kind": "app", "zzz": 1}}))
for r in (0, 1, 31, 69, 70, -1, "x"): print("api_revision", r, raw({**H, "api_revision": r}))
print("request before hello ", raw({"type": "request", "id": "1", "method": "server.version"}))
print("binary hello         ", raw(json.dumps(H).encode()))
print("label                ", raw({**H, "client": {**H["client"], "label": "studio"}}))
print("bad json             ", raw("{"))
print("no hello for 12 s    ", end=" ", flush=True)
ws = WS("/api/control", CONTROL); t = time.time()
try: print(ws.recv(40))
except (EOFError, TimeoutError) as e: print(type(e).__name__, e, f"after {time.time()-t:.1f}s")
print("--- reconnect")
a = Control("reco"); cid, tok = a.hello["client"]["id"], a.hello["client"]["reconnect_token"]
s = a.call("session.create", {"label": "reco"})["session_id"]
print("attach", list(a.call("session.attach", {"session_id": s})))
a.ws.s.shutdown(2); time.sleep(0.3)
for f in ({"client": {**H["client"], "id": cid, "reconnect_token": tok}}, {"reconnect": {"client_id": cid, "token": tok}},
          {"reconnect_token": tok}, {"client_id": cid, "reconnect_token": tok}):
    r = json.loads(raw({**H, **f})[0]); print(list(f), "same id:", r.get("client", {}).get("id") == cid, r if r["type"] != "welcome" else "")
