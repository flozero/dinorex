"""Logging proxy: tap.py PROXY_SOCK LOG. Point your own `rex` CLI at PROXY_SOCK to see the frames it exchanges with the lab server."""
import os, socket, struct, sys, threading
from rexc import SOCK

def frames(side, log, src, dst, state):
    f = src.makefile("rb", buffering=0)
    def ex(n):
        b = b""
        while len(b) < n:
            d = f.read(n - len(b))
            if not d: raise EOFError
            b += d
        return b
    try:
        head = b""
        while not head.endswith(b"\r\n\r\n"): head += ex(1)
        head = b"\r\n".join(l for l in head.split(b"\r\n") if not l.lower().startswith(b"sec-websocket-extensions"))  # no deflate, so frames stay readable
        dst.sendall(head)
        log(side, "HTTP", head.decode())
        if side == "S" and b" 101 " not in head.split(b"\r\n")[0]: raise EOFError
        if side == "C" and b"pgrade" not in head: raise EOFError
        while True:
            h = ex(2); raw = h; n = h[1] & 127
            if n == 126: x = ex(2); raw += x; n = struct.unpack(">H", x)[0]
            elif n == 127: x = ex(8); raw += x; n = struct.unpack(">Q", x)[0]
            m = ex(4) if h[1] & 128 else b""
            d = ex(n); dst.sendall(raw + m + d)
            if m: d = bytes(b ^ m[i % 4] for i, b in enumerate(d))
            op = h[0] & 15
            log(side, f"op{op} len{n}", d.decode(errors="replace") if op == 1 else d[:160].hex(" ") + "   " + repr(d[:160]))
    except (EOFError, OSError): pass
    for s in (src, dst):
        try: s.shutdown(socket.SHUT_RDWR)
        except OSError: pass

def main(path, logfile):
    if os.path.exists(path): os.unlink(path)
    srv = socket.socket(socket.AF_UNIX); srv.bind(path); os.chmod(path, 0o600); srv.listen(20)
    out, n, lock = open(logfile, "a", buffering=1), 0, threading.Lock()
    while True:
        a, _ = srv.accept(); n += 1; me = n
        b = socket.socket(socket.AF_UNIX); b.connect(SOCK)
        def log(side, kind, text, me=me):
            with lock: out.write(f"#{me} {side} {kind}: {text[:6000]}\n")
        threading.Thread(target=frames, args=("C", log, a, b, None), daemon=True).start()
        threading.Thread(target=frames, args=("S", log, b, a, None), daemon=True).start()
main(*sys.argv[1:])
