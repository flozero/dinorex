"""Minimal Rex client on the Python standard library. Only for the private lab server ($LAB/rex.sock)."""
import base64, collections, json, os, socket, struct, threading, time

LAB = os.environ["LAB"]
SOCK = os.environ.get("REX_LAB_SOCK", LAB + "/rex.sock")
CONTROL, TERMINAL = "rex.control.v1", "rex.data.terminal.v1"
T = "com.superlogical.terminal"


class RexError(Exception):
    pass


class WS:
    """Client side of RFC 6455 over a Unix socket."""

    def __init__(self, path, proto, sock=SOCK):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.connect(sock)
        key = base64.b64encode(os.urandom(16)).decode()
        head = f"GET {path} HTTP/1.1\r\nHost: rex\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n"
        if proto:
            head += f"Sec-WebSocket-Protocol: {proto}\r\n"
        self.s.sendall((head + "\r\n").encode())
        buf = b""
        while b"\r\n\r\n" not in buf:
            d = self.s.recv(1)
            if not d:
                break
            buf += d
        self.response = buf.decode(errors="replace")
        if " 101 " not in self.response.split("\r\n")[0]:
            raise RexError(self.response + self.s.recv(4096).decode(errors="replace"))
        self.lock, self.close_code = threading.Lock(), None

    def send(self, data, op=None):
        if op is None:
            op = 1 if isinstance(data, str) else 2
        if isinstance(data, str):
            data = data.encode()
        n, mask = len(data), os.urandom(4)
        h = bytes([0x80 | op]) + (bytes([0x80 | n]) if n < 126 else b"\xfe" + struct.pack(">H", n) if n < 65536 else b"\xff" + struct.pack(">Q", n))
        k = (mask * (n // 4 + 1))[:n]
        body = (int.from_bytes(data, "big") ^ int.from_bytes(k, "big")).to_bytes(n, "big") if n else b""
        with self.lock:
            self.s.sendall(h + mask + body)

    def _exact(self, n):
        out = bytearray()
        while len(out) < n:
            d = self.s.recv(n - len(out))
            if not d:
                raise EOFError
            out += d
        return bytes(out)

    def recv(self, timeout=None):
        """One whole message: (opcode, bytes). Raises EOFError after a close, socket.timeout on timeout."""
        self.s.settimeout(timeout)
        msg, first = b"", None
        while True:
            a, b = self._exact(2)
            n = b & 127
            if n == 126: n = struct.unpack(">H", self._exact(2))[0]
            elif n == 127: n = struct.unpack(">Q", self._exact(8))[0]
            d, op = self._exact(n), a & 15
            if op == 8:
                self.close_code = (struct.unpack(">H", d[:2])[0], d[2:].decode(errors="replace")) if n >= 2 else (None, "")
                raise EOFError(self.close_code)
            if op == 9: self.send(d, 10); continue
            if op == 10: continue
            first = first or op
            msg += d
            if a & 128:
                return first, msg

    def close(self, code=1000):
        try: self.send(struct.pack(">H", code), 8)
        except OSError: pass
        self.s.close()


class Control:
    def __init__(self, name="lab", kind="app", platform="linux", trace=False, sock=SOCK, api_revision=69, **hello):
        self.ws, self.trace = WS("/api/control", CONTROL, sock), trace
        self.n, self.pending, self.events = 0, {}, collections.deque()
        self.cv, self.closed, self.on_event = threading.Condition(), None, None
        info = {"kind": kind, "platform": platform, "name": name, "version": "0"}
        self.hello_sent = {"type": "hello", "client": info, "api_revision": api_revision, **hello}
        self._send(self.hello_sent)
        self.hello = json.loads(self.ws.recv(5)[1])
        threading.Thread(target=self._pump, daemon=True).start()

    def _send(self, m):
        if self.trace: print(">>", json.dumps(m)[:1500])
        self.ws.send(json.dumps(m))

    def _pump(self):
        try:
            while True:
                m = json.loads(self.ws.recv()[1])
                if self.trace: print("<<", json.dumps(m)[:1500])
                if m.get("type") == "event" and self.on_event: self.on_event(m)
                with self.cv:
                    (self.events.append(m) if m.get("type") == "event" else self.pending.__setitem__(m.get("id"), m))
                    self.cv.notify_all()
        except (EOFError, OSError) as e:
            with self.cv:
                self.closed = self.ws.close_code or repr(e)
                self.cv.notify_all()

    def send_req(self, method, params=None):
        with self.cv:
            self.n += 1
            i = f"r{self.n}"
        self._send({"type": "request", "id": i, "method": method, "payload": params or {}})
        return i

    def wait_req(self, i, timeout=15):
        with self.cv:
            if not self.cv.wait_for(lambda: i in self.pending or self.closed, timeout): raise TimeoutError(i)
            if i not in self.pending: raise RexError(f"closed {self.closed}")
            m = self.pending.pop(i)
        if m.get("error"): raise RexError(json.dumps(m["error"]))
        return m.get("payload")

    def call(self, method, params=None, timeout=15):
        return self.wait_req(self.send_req(method, params), timeout)

    def try_call(self, method, params=None, timeout=15):
        try: return self.call(method, params, timeout)
        except RexError as e: return {"ERROR": str(e)}

    def wait_event(self, pred, timeout=5):
        end = time.time() + timeout
        with self.cv:
            while True:
                for e in list(self.events):
                    if pred(e): self.events.remove(e); return e
                if not self.cv.wait(max(0, end - time.time())) and time.time() >= end: return None

    def drain(self, wait=0.4):
        time.sleep(wait)
        with self.cv:
            out = list(self.events); self.events.clear()
        return out

    def ticket(self, sid, bid, ref="terminal", proto=TERMINAL):
        return self.call("data.connect", {"session_id": sid, "block_id": bid, "data_ref_id": ref, "subprotocol": proto})["ticket"]


class Data:
    """Data socket: HELLO = 0x01 + the 16 ticket bytes, then WELCOME (32 bytes) and the block's stream."""

    def __init__(self, ticket=None, proto=TERMINAL, hello=None, sock=SOCK):
        self.ws = WS("/api/data", proto, sock)
        self.ws.send(hello if hello is not None else b"\x01" + base64.urlsafe_b64decode(ticket + "=="))
        self.reply = self.ws.recv(5)[1]
        if self.reply[0] == 0x81:
            self.token = self.reply[1:17]
            self.resume_ms, self.nonce = struct.unpack("<IQ", self.reply[20:32])
        self.count = 0

    @classmethod
    def resume(cls, token, count, proto=TERMINAL):
        return cls(proto=proto, hello=b"\x02" + token + struct.pack("<Q", count))

    def bytes(self, seconds):
        b = b"".join(x for _, x in self.frames(seconds)); self.count += len(b)
        return b

    def frames(self, seconds):
        """Every (opcode, bytes) received during `seconds`, until the stream closes."""
        end, out = time.time() + seconds, []
        try:
            while time.time() < end: out.append(self.ws.recv(max(0.01, end - time.time())))
        except (TimeoutError, EOFError, ConnectionError): pass
        return out


def terminal_session(c, label="lab", flavor=T + ".shell", options=None):
    """New session with one block, attached and owned. Returns (session_id, block_id)."""
    sid = c.call("session.create", {"label": label})["session_id"]
    c.call("session.attach", {"session_id": sid})
    r = c.call("session.new_window", {"session_id": sid, "layout": {"block": {"flavor": flavor, **({"options": options} if options else {})}}})
    view = c.call("session.view", {"session_id": sid})
    bid = view["windows"][0]["layers"][0]["blocks"][0]["block_id"]
    c.call("session.own_block", {"session_id": sid, "block_ids": [bid], "mode": "take"})
    return sid, bid


def key(name, text="", mods="", action="press", cp=None):
    """Key object of client.key and of block.event 'key'."""
    if cp is None: cp = ord(name[4:]) if name.startswith("key_") else ord(text) if text and name != "enter" else 0
    return {"key": name, "mods": mods, "consumed_mods": "shift" if text.isupper() else "", "text": text,
            "unshifted_codepoint": cp, "composing": False, "action": action}
