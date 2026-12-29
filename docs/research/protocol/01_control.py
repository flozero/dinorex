"""Control socket: HELLO shape, request/response/error envelopes, event envelope."""
import json
from rexc import *
c = Control(trace=True)
print("HTTP", c.ws.response.strip().split("\r\n"))
print("HELLO REPLY", json.dumps(c.hello, indent=1))
print(json.dumps(c.try_call("session.bootstrap", {"event_scope": "all"}))[:3000])
c.try_call("nope.nope")
c.try_call("session.create", {"label": "one"})
c.drain()
