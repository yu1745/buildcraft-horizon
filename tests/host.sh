#!/usr/bin/env bash
# Every test that needs no game: the engine simulation and the piston animation, the travelling
# items and the diamond pipe's routing, the expression interpreter, the variable model evaluator, the
# bake, and the GUI framework's arithmetic. They time nothing, so they run on any machine.
#   tests/host.sh            all of them
#   tests/host.sh engine|transport|plug|models|gui|inventory|fluid|marker|chunk|statement|gate|robotics|bake|wp15|wp17
# Binaries and the bake's output go to .build-test/ (BC_TEST_DIR changes that).
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
out=${BC_TEST_DIR:-"$root/.build-test"}
export SPIKE_BAKE_OUT="$out/bake"
rustc=${BC_RUSTC:-+1.99.1}
mkdir -p "$out"

compat() {
    rustc "$rustc" --edition 2024 --test "$root/tests/compat.rs" -o "$out/compat-tests"
    "$out/compat-tests"
}
config() {
    rustc "$rustc" --edition 2024 --test "$root/tests/config.rs" -o "$out/config-tests"
    "$out/config-tests"
}
engine() {
    rustc "$rustc" --edition 2024 --test "$root/tests/engine.rs" -o "$out/engine-tests"
    "$out/engine-tests"
}
advance() {
    rustc "$rustc" --edition 2024 --test "$root/tests/advance.rs" -o "$out/advance-tests"
    "$out/advance-tests"
}
transport() {
    rustc "$rustc" --edition 2024 --test "$root/tests/transport.rs" -o "$out/transport-tests"
    "$out/transport-tests"
}
# A fluid pipe's seven sections (wp10): the delay ring, the equal split, the behaviours.
fluidpipe() {
    rustc "$rustc" --edition 2024 --test "$root/tests/fluidpipe.rs" -o "$out/fluidpipe-tests"
    "$out/fluidpipe-tests"
}
# A power pipe's buffers, loss, allocation, limits and one-pipe-a-tick order (wp11).
powerpipe() {
    rustc "$rustc" --edition 2024 --test "$root/tests/powerpipe.rs" -o "$out/powerpipe-tests"
    "$out/powerpipe-tests"
}
guide() {
    rustc "$rustc" --edition 2024 --test "$root/tests/guide.rs" -o "$out/guide-tests"
    "$out/guide-tests"
}
gui() {
    rustc "$rustc" --edition 2024 --test "$root/tests/gui.rs" -o "$out/gui-tests"
    "$out/gui-tests"
}
fluid() {
    rustc "$rustc" --edition 2024 --test "$root/tests/fluid.rs" -o "$out/fluid-tests"
    "$out/fluid-tests"
}
tank() {
    rustc "$rustc" --edition 2024 --test "$root/tests/tank.rs" -o "$out/tank-tests"
    "$out/tank-tests"
}
# The MJ battery, the FE boundary and the dynamo simulation (wp06).
mj() {
    rustc "$rustc" --edition 2024 --test "$root/tests/mj.rs" -o "$out/mj-tests"
    "$out/mj-tests"
}
# A pipe holder's parts (wp08): the geometry and which part a ray meets, the wires and their
# systems. No Horizon type is involved.
plug() {
    rustc "$rustc" --edition 2024 --test "$root/src/silicon/plug/logic.rs" -o "$out/wp13-tests"
    "$out/wp13-tests"
    rustc "$rustc" --edition 2024 --test "$root/tests/plug.rs" -o "$out/plug-tests"
    "$out/plug-tests"
}
inventory() {
    rustc "$rustc" --edition 2024 --test "$root/tests/inventory.rs" -o "$out/inventory-tests"
    "$out/inventory-tests"
}
models() {
    "$root/tests/models.sh"
}
# The marker graph and volume boxes (wp19), and the chunk loader's ownership.
marker() {
    rustc "$rustc" --edition 2024 --test "$root/tests/marker.rs" -o "$out/marker-tests"
    "$out/marker-tests"
}
chunk() {
    rustc "$rustc" --edition 2024 --test "$root/tests/chunk.rs" -o "$out/chunk-tests"
    "$out/chunk-tests"
}
# 门变体与配置存盘（WP12）。
gate() {
    rustc "$rustc" --edition 2024 --test "$root/tests/gate.rs" -o "$out/gate-tests"
    "$out/gate-tests"
}
# The statement registry, saved form, wrappers and trigger formulas (wp04).
statement() {
    rustc "$rustc" --edition 2024 --test "$root/tests/statement.rs" -o "$out/statement-tests"
    "$out/statement-tests"
}
silicon() {
    rustc "$rustc" --edition 2024 --test "$root/tests/silicon.rs" -o "$out/silicon-tests"
    "$out/silicon-tests"
}

# The distiller and heat exchanger rules (wp17).
wp15() {
    rustc "$rustc" --edition 2024 --test "$root/tests/wp15.rs" -o "$out/wp15-tests"
    "$out/wp15-tests"
}
wp16() {
    rustc "$rustc" --edition 2024 --test "$root/tests/wp16.rs" -o "$out/wp16-tests"
    "$out/wp16-tests"
}
wp17() {
    rustc "$rustc" --edition 2024 --test "$root/tests/wp17.rs" -o "$out/wp17-tests"
    "$out/wp17-tests"
}
# The robot's battery/charging, board table, item data, station/identity book, movement and
# render brightness (wp26). No Horizon type is involved.
robotics() {
    rustc "$rustc" --edition 2024 --test "$root/tests/robot_ai.rs" -o "$out/robot-ai-tests"
    "$out/robot-ai-tests"
    rustc "$rustc" --edition 2024 --test "$root/tests/robotics.rs" -o "$out/robotics-tests"
    "$out/robotics-tests"
}
# The snapshot data, rules, rotation and security (wp20); no Horizon type.
quarry() {
    rustc "$rustc" --edition 2024 --test "$root/src/builders/quarry/plan.rs" -o "$out/quarry-tests"
    "$out/quarry-tests"
}
filler() {
    rustc "$rustc" --edition 2024 --test "$root/tests/wp23.rs" -o "$out/filler-tests"
    "$out/filler-tests"
}
builders() {
    rustc "$rustc" --edition 2024 --test "$root/tests/builders.rs" -o "$out/builders-tests"
    "$out/builders-tests"
}
# The bake tool as the importer runs it: five engine shells and the gate's 240 states.
bake() {
    rm -rf -- "$out/bake-tool"
    "$root/tools/bake_bcmodels" "$out/bake-tool" buildcraftlib all
    local engine gate
    engine=$(find "$out/bake-tool/assets/buildcraftlib/models/block/engine" -name '*.json' | wc -l)
    gate=$(find "$out/bake-tool/assets/buildcraftlib/models/block/gate" -name '*.json' | wc -l)
    [[ $engine == 5 && $gate == 240 ]] || { echo "bake wrote $engine engine and $gate gate models" >&2; exit 1; }
    echo "bake tool: $engine engine models, $gate gate models"
}

wp18() {
    rustc "$rustc" --edition 2024 --test "$root/src/worldgen/oil/oilgen.rs" -o "$out/wp18-tests"
    "$out/wp18-tests"
    rustc "$rustc" --edition 2024 "$root/tests/wp18_oracle.rs" -o "$out/wp18-oracle"
    "$out/wp18-oracle" | cmp - <(gzip -dc "$root/tests/wp18_oracle.gz")
}

wp28() {
    rustc "$rustc" --edition 2024 --test "$root/tests/wp28.rs" -o "$out/wp28-tests"
    "$out/wp28-tests"
}

if (($#)); then
    for suite in "$@"; do
        case $suite in
            engine|advance|transport|fluidpipe|powerpipe|plug|models|gui|inventory|fluid|tank|mj|marker|chunk|statement|gate|silicon|robotics|builders|quarry|filler|bake|wp15|wp17|wp18|wp16|guide|compat|config|wp28) "$suite" ;;
            *) echo "unknown suite '$suite'" >&2; exit 2 ;;
        esac
    done
else
    config
    engine
    advance
    transport
    fluidpipe
    powerpipe
    plug
    models
    gui
    inventory
    fluid
    tank
    mj
    marker
    chunk
    statement
    gate
    silicon
    robotics
    builders
    quarry
    filler
    bake
    wp15
    wp17
    wp18
    wp16
    guide
    compat
    wp28
fi
