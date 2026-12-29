"""Every block type: which data source it serves, what its stream looks like, which generic methods it takes."""
import json, re, sys
from rexc import *
F = LAB + "/files"
c = Control("blocks")
APC = re.compile(rb"\x1b_rex1;(\d+);(.*?)\x1b\\", re.S)
def text(b):
    b = APC.sub(b"", b); b = re.sub(rb"\x1b[_PX^\]].*?(\x1b\\|\x07)", b"", b, flags=re.S)
    b = re.sub(rb"\x1b\[\d*;?\d*H", b"\n", b); b = re.sub(rb"\x1b\[[0-9;?<>=:]*[ -/]*[@-~]|\x1b[()].|\x1b.", b"", b)
    return "\n".join(l.rstrip() for l in b.decode(errors="replace").splitlines() if l.strip())
def probe(flavor, options=None, ref="terminal", proto=TERMINAL):
    print("\n=====", flavor, options or "")
    try: sid, bid = terminal_session(c, "b", flavor, options)
    except RexError as e: print("create failed", e); return
    call = lambda m, a=None: c.try_call("block.method", {"session_id": sid, "block_id": bid, "method": m, "args": a or {}})
    blk = c.call("session.view", {"session_id": sid})["windows"][0]["layers"][0]["blocks"][0]
    print("view block:", {k: v for k, v in blk.items() if k in ("ui", "drag", "drop", "label", "availability", "flavor")})
    try: d = Data(c.ticket(sid, bid, ref, proto))
    except (RexError, EOFError) as e: print("data", ref, "->", e); return sid, bid, None
    print("data reply", d.reply[:2].hex())
    first = d.bytes(1); print("first", first[:10], len(first), [j.decode() for _, j in APC.findall(first)], "close", d.ws.close_code)
    print("resize:", call("resize", {"columns": 70, "rows": 14, "cell_width_px": 10, "cell_height_px": 20}))
    print("set_theme:", call("set_theme", {"foreground": "ffffff", "background": "101010"}))
    print("size:", str(call("size"))[:150]); print("modes:", str(call("modes"))[:150]); print("write:", call("write", {"data": ""})); print("format:", str(call("format"))[:120])
    b = d.bytes(1); print("after resize", len(b), [j.decode() for _, j in APC.findall(b)]); print(text(b)[:900])
    return sid, bid, d
if __name__ == "__main__":
    probe("com.superlogical.terminal.shell", {"command": ["cat"]})
    probe("com.superlogical.fs.browser", {"working_dir": F})
    probe("com.superlogical.viewer.file", {"path": F + "/long.txt"})
    probe("com.superlogical.onboarding.onboarding")
    probe("com.superlogical.fs.fs", {"working_dir": F})
    probe("com.superlogical.tunnel.dial", {"host": "127.0.0.1", "port": 9})
    probe("com.superlogical.tunnel.listen", {"port": 0})
    probe("com.superlogical.audio.speaker")
    probe("com.superlogical.audio.microphone")
