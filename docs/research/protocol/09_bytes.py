"""rex.data.bytes.v1: tunnels, file upload/download, drag out, drop in; and which ref/subprotocol the audio blocks accept."""
import base64, io, json, os, tarfile, uuid, http.server, functools, itertools
from rexc import *
BYTES = "rex.data.bytes.v1"
c, other = Control("bytes"), Control("intruder")
sid = c.call("session.create", {"label": "bytes"})["session_id"]
c.call("session.attach", {"session_id": sid}); other.call("session.attach", {"session_id": sid})
new = lambda fl, o=None: c.call("session.new_block", {"session_id": sid, "flavor": fl, "options": o or {}})["block_id"]
meth = lambda b, m, a=None, cl=c: cl.try_call("block.method", {"session_id": sid, "block_id": b, "method": m, "args": a or {}})
ref = lambda: "conn:" + base64.b32encode(os.urandom(16)).decode().rstrip("=")
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), type("H", (http.server.BaseHTTPRequestHandler,), {"do_GET": lambda s: (s.send_response(200), s.end_headers(), s.wfile.write(b"pong")), "log_message": lambda *a: None}))
threading.Thread(target=srv.serve_forever, daemon=True).start(); port = srv.server_port
read = lambda d, t=2: [b for _, b in d.frames(t)]

dial = new("com.superlogical.tunnel.dial", {"host": "127.0.0.1", "port": port}); print("dial info", meth(dial, "info"))
d = Data(c.ticket(sid, dial, ref(), BYTES), BYTES); d.ws.send(b"GET / HTTP/1.0\r\n\r\n"); d.ws.send(b""); f = read(d)
print("dial frames", [len(x) for x in f], b"".join(f)[-4:], "close", d.ws.close_code)
for l, cl, r in (("free-form ref", c, "conn:abc"), ("no prefix", c, "terminal"), ("not the owner", other, ref())):
    try: d = Data(cl.ticket(sid, dial, r, BYTES), BYTES); read(d, 0.5); print(f"dial, {l}:", hex(d.reply[0]), d.ws.close_code)
    except (RexError, EOFError) as e: print(f"dial, {l}:", e)
bad = new("com.superlogical.tunnel.dial", {"host": "127.0.0.1", "port": 1}); d = Data(c.ticket(sid, bad, ref(), BYTES), BYTES); read(d, 1); print("dial refused target:", d.ws.close_code)
lis = new("com.superlogical.tunnel.listen", {"port": 0}); addr = meth(lis, "info")["address"]; print("listen", addr)
s = socket.create_connection(("127.0.0.1", int(addr.split(":")[1]))); s.sendall(b"hi from tcp")
e = c.wait_event(lambda e: "connection_requested" in json.dumps(e)); req = e["payload"]["payload"]["event"]["payload"]; print("event", json.dumps(req))
d = Data(c.ticket(sid, lis, req["payload"]["ref"], BYTES), BYTES); print("got", d.ws.recv(2)); d.ws.send(b"answer"); print("tcp side got", s.recv(100)); s.close()

fs = new("com.superlogical.fs.fs", {"working_dir": LAB + "/up"})
b = io.BytesIO(); t = tarfile.open(fileobj=b, mode="w"); i = tarfile.TarInfo("mine.txt"); i.size = 4; t.addfile(i, io.BytesIO(b"mine")); t.close()
r = "upload:" + str(uuid.uuid4()); u = meth(fs, "upload_begin", {"ref": r, "path": "", "roots": 1, "entries": 1, "size": 4}); print("upload_begin", u)
d = Data(u["ticket"], BYTES); d.ws.send(b.getvalue()); d.ws.send(b""); read(d); print("upload close", d.ws.close_code, open(LAB + "/up/mine.txt").read())
r = "download:" + str(uuid.uuid4()); u = meth(fs, "download_begin", {"ref": r, "paths": ["mine.txt"]}); d = Data(u["ticket"], BYTES); f = read(d)
print("download", u, "last frame empty:", f[-1] == b"", tarfile.open(fileobj=io.BytesIO(b"".join(f))).getnames(), d.ws.close_code)

print("--- drag out of fs.browser, drop into blocks")
br = new("com.superlogical.fs.browser", {"working_dir": LAB + "/files"}); v = Data(c.ticket(sid, br)); v.bytes(0.6)
for y in (1, 2):
    it = meth(br, "drag", {"at": {"x": 4, "y": y}})["items"][0]; print("item", it)
    d = Data(c.ticket(sid, br, it["ref"], BYTES), BYTES); f = read(d); x = b"".join(f); print("  drag stream", len(x), x[:20], "is tar", x[257:262] == b"ustar", d.ws.close_code)
print("drop path, same host:", meth(br, "drop", {"at": {"x": 4, "y": 8}, "items": [{"kind": "file", "name": "mine.txt", "size": 4, "path": LAB + "/up/mine.txt"}]}))
r = meth(br, "drop", {"items": [{"kind": "file", "name": "fromclient.txt", "size": 5}]}); print("drop without path:", r)
for s_ in (r.get("send") or []):
    b = io.BytesIO(); t = tarfile.open(fileobj=b, mode="w"); i = tarfile.TarInfo("fromclient.txt"); i.size = 5; t.addfile(i, io.BytesIO(b"bytes")); t.close()
    d = Data(c.ticket(sid, br, s_["ref"], BYTES), BYTES); d.ws.send(b.getvalue()); d.ws.send(b""); read(d, 1); print("  sent as tar", d.ws.close_code)
time.sleep(0.4); print("files now", sorted(os.listdir(LAB + "/files")))
sh = new("com.superlogical.terminal.shell", {"command": ["cat"]}); v = Data(c.ticket(sid, sh)); v.bytes(0.8)
open(LAB + "/up/a b.txt", "w").write("x")
print("shell drop, path exists here:", meth(sh, "drop", {"items": [{"kind": "file", "name": "a b.txt", "path": LAB + "/up/a b.txt"}]}), v.bytes(0.5))
r = meth(sh, "drop", {"items": [{"kind": "file", "name": "a b.txt", "size": 5}]}); print("shell drop, no path:", r)
for body in (b"bytes", b.getvalue()):
    r = meth(sh, "drop", {"items": [{"kind": "file", "name": "a b.txt", "size": 5}]})
    d = Data(c.ticket(sid, sh, r["send"][0]["ref"], BYTES), BYTES); d.ws.send(body); d.ws.send(b""); read(d, 1); print("  sent", "raw" if body == b"bytes" else "tar", d.ws.close_code, v.bytes(0.5))
print("shell drop text:", meth(sh, "drop", {"items": [{"kind": "data", "mime": "text/plain", "data": base64.b64encode(b"some text").decode()}]}), v.bytes(0.5))

print("--- audio")
for fl in ("speaker", "microphone"):
    a = new("com.superlogical.audio." + fl); time.sleep(0.3); print(fl, json.dumps(meth(a, "status"))[:160])
    ok = []
    for r, p in itertools.product(("audio", "pcm", fl, "stream", "data", "terminal"), ("rex.data.audio.v1", "rex.data.pcm.v1", BYTES, f"rex.data.{fl}.v1")):
        d = Data(c.ticket(sid, a, r, p), p); d.frames(0.25)
        if not (d.ws.close_code and d.ws.close_code[1] == "data provider unavailable"): ok.append((r, p, hex(d.reply[0]), d.ws.close_code))
        d.ws.close()
    print("  accepted:", ok)
