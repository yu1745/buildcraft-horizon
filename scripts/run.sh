#!/usr/bin/env bash
# Launches the task's isolated client on the real display with its control socket. The socket and
# the client binary both carry the task's name: tasks running at once never share either, and a
# task stops only the process it started.
#   ./scripts/run.sh [任务名] [-- 游戏参数]
# 960x540, no fullscreen, no offscreen. BC_RENDER_DISTANCE (default 4) sets the view distance.
# A GUI compared with a baseline is captured at the baseline's own size (BC_WIDTH, BC_HEIGHT):
# BuildCraft's baselines are 1280x720, 640x360 at GUI scale 2.
# The client is bound to cores 4-7 (BC_CLIENT_CPUS, "-" to leave it unbound): the port's rule, so a
# measurement's frame times are not taken while the machine's other work moves the client between
# cores.
set -euo pipefail
source "$(dirname "$0")/env.sh"
if (($#)); then shift; fi
mkdir -p "$game"/{control,home,runtime}
client="$game/runtime/horizon-client-bc-$task"
if [[ ! -x "$client" ]]; then
    cp --reflink=auto "$horizon/horizon-client" "$client"
fi
chmod 700 "$game/control"
if [[ ${HORIZON_AUDIO:-0} == 1 ]]; then
    unset HORIZON_NO_AUDIO
else
    export HORIZON_NO_AUDIO=1
fi
bind=()
if [[ ${BC_CLIENT_CPUS:-4-7} != - ]]; then
    bind=(taskset -c "${BC_CLIENT_CPUS:-4-7}")
fi
exec env DISPLAY=:0 WINIT_X11_SCALE_FACTOR=1 XDG_RUNTIME_DIR="$game/control" \
    "${bind[@]}" "$client" --resources "$horizon/resources" \
    --game-dir "$game" --home "$game/home" \
    --control --control-socket "$game/control/bc-$task.sock" \
    --width "${BC_WIDTH:-960}" --height "${BC_HEIGHT:-540}" --render-distance "${BC_RENDER_DISTANCE:-4}" "$@"
