#!/bin/bash
# Private Rex server for the experiments. Usage: server.sh start|stop|env
# Everything (socket, state, config, runtime dir, home) lives under $LAB, never in the user's dirs.
LAB="${LAB:?set LAB to a private directory}"
mkdir -p "$LAB"/{run,state,home,cfg,cache,data}; chmod 700 "$LAB/run"
SOCK="$LAB/rex.sock"
penv() { env -i PATH="$PATH" LANG=C.UTF-8 TERM=xterm-256color SHELL=/bin/bash \
  HOME="$LAB/home" XDG_RUNTIME_DIR="$LAB/run" XDG_CONFIG_HOME="$LAB/cfg" \
  XDG_STATE_HOME="$LAB/state" XDG_CACHE_HOME="$LAB/cache" XDG_DATA_HOME="$LAB/data" "$@"; }
case "$1" in
  start)
    [ -f "$LAB/init.lua" ] || echo '-- empty' > "$LAB/init.lua"
    penv setsid rex server run --listen "unix://$SOCK" --state-dir "$LAB/state/rex" \
      --config "$LAB/init.lua" --log-level debug > "$LAB/server.log" 2>&1 &
    for _ in $(seq 50); do [ -S "$SOCK" ] && break; sleep 0.1; done
    pgrep -x rex -a | awk -v s="unix://$SOCK" '$6==s{print $1}' > "$LAB/pid"
    echo "pid $(cat "$LAB/pid") sock $SOCK" ;;
  stop) kill "$(cat "$LAB/pid")" ;;
  cli) shift; penv rex -S "unix://$SOCK" --autostart=false "$@" ;;
esac
