"""Terminal data stream: WELCOME, snapshot, rex1 APC messages, REJECT reasons, resume, close codes."""
import json, re
from rexc import *
c = Control("data")
sid, bid = terminal_session(c, "data")
M = lambda m, a=None: c.try_call("block.method", {"session_id": sid, "block_id": bid, "method": m, "args": a or {}})
APC = re.compile(rb"\x1b_rex1;(\d+);(.*?)\x1b\\", re.S)
apcs = lambda b: [(int(n), j.decode()) for n, j in APC.findall(b)]

d = Data(c.ticket(sid, bid))
print("WELCOME", len(d.reply), "bytes, resume_ms", d.resume_ms, "nonce", d.nonce, "pad", d.reply[17:20])
b = d.bytes(1)
print("first bytes", b[:24]); print("APC after snapshot, nonce ok:", [(n == d.nonce, j) for n, j in apcs(b)])
print("resize", M("resize", {"columns": 91, "rows": 27, "cell_width_px": 9, "cell_height_px": 18}))
print("set_theme", M("set_theme", {"foreground": "d6deeb", "background": "011627", "cursor": "80a4c2", "palette": ["1=ff0000"]}))
for n, j in apcs(d.bytes(0.6)): print("  APC", n == d.nonce, j)
M("write", {"data": "echo h''i\r"}); print("echo hi in stream:", b"hi\r\n" in d.bytes(0.6))
M("write", {"data": "printf '\\033_rex1;1;{\"type\":\"resize\",\"cols\":5,\"rows\":5}\\033\\\\'\r"})
print("forged APC (nonce ok?)", [(n == d.nonce, j) for n, j in apcs(d.bytes(0.6))])

print("--- resume")
d.ws.s.shutdown(2); M("write", {"data": "echo a''way\r"}); time.sleep(0.3)
r = Data.resume(d.token, d.count); print("reply", hex(r.reply[0]), "same nonce", r.nonce == d.nonce, "missed output replayed:", b"away" in (x := r.bytes(0.5)), "snapshot again:", b"GHOSTSNP" in x)
r.ws.close(1000); time.sleep(0.2)

print("--- rejects")
def rej(label, **k):
    try:
        x = Data(**k); print(f"{label:22}", x.reply[:2].hex(" "), end=" ")
        x.frames(1); print("close", x.ws.close_code)
    except EOFError as e: print(f"{label:22}", "closed", e)
rej("unknown ticket", ticket="A" * 22)
t = c.ticket(sid, bid); k = Data(t); rej("reused ticket", ticket=t)
rej("second stream", ticket=c.ticket(sid, bid)); k.ws.close(); time.sleep(0.2)
rej("wrong subprotocol", ticket=c.ticket(sid, bid), proto="rex.data.bytes.v1")
rej("unknown data_ref", ticket=c.ticket(sid, bid, ref="nope"))
rej("malformed", hello=b"\x01")
rej("bad resume", hello=b"\x02" + bytes(24))
print("--- end of program")
d = Data(c.ticket(sid, bid)); d.bytes(0.5); c.drain(0)
M("write", {"data": "exit 3\r"}); print("APC", [j for _, j in apcs(d.bytes(2))], "close", d.ws.close_code)
for e in c.drain():
    p = e["payload"]["payload"].get("event", {}); print("event", p.get("type"), json.dumps(p.get("payload"))[:200])
