#!/bin/bash
# Private PipeWire for the audio experiments, in $LAB/run where server.sh puts the Rex server too.
# Start it before server.sh. It cannot reach the user's sound: no /dev/snd, no session bus, and the
# session manager runs its `policy` profile, which loads no hardware. Its only output is a null sink.
# Usage: sound.sh start|stop
LAB="${LAB:?set LAB to a private directory}"
mkdir -p "$LAB"/{run,state,home,cfg}; chmod 700 "$LAB/run"
case "$1" in
  start)
    setsid bwrap --dev-bind / / --tmpfs /dev/snd --clearenv --setenv PATH "$PATH" \
      --setenv HOME "$LAB/home" --setenv XDG_RUNTIME_DIR "$LAB/run" \
      --setenv XDG_CONFIG_HOME "$LAB/cfg" --setenv XDG_STATE_HOME "$LAB/state" \
      bash -c 'pipewire & sleep 0.5; pipewire-pulse & wireplumber -p policy & wait' > "$LAB/sound.log" 2>&1 &
    echo $! > "$LAB/sound.pid"
    sleep 1.5
    echo "pid $(cat "$LAB/sound.pid")" ;;
  stop) kill -- "-$(cat "$LAB/sound.pid")" ;;
esac
