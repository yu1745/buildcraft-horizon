#!/usr/bin/env bash
# Shared settings of build.sh and run.sh. `source scripts/env.sh [任务名]` sets:
#   root    this project
#   task    the task name (default R0): names the game directory, so tasks do not share one
#   game    ~/Desktop/mc/horizon/bc-dev-<task>
#   sdk     the Horizon commit everything is pinned to
#   vendor  the shared, read-only Horizon checkout
#   rust    the toolchain that vendor needs (override with RUSTUP_TOOLCHAIN)
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
task=${1:-R0}
if [[ ! $task =~ ^[a-zA-Z0-9][a-zA-Z0-9_-]*$ ]]; then
    echo "Expected a task name containing letters, digits, underscores or hyphens" >&2
    exit 2
fi
horizon=${BC_HORIZON_HOME:-"$HOME/Desktop/mc/horizon"}
game="$horizon/bc-dev-$task"
sdk=a397caeaceaf33013856fcc42e439022effa5edb
vendor=${BC_SDK_DIR:-"$root/../vendor/horizon-${sdk:0:7}"}
rust=${RUSTUP_TOOLCHAIN:-1.99.1}
