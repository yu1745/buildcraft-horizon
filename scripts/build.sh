#!/usr/bin/env bash
# Builds buildcraft.hmod and horizon-wasm-std.wasm into the task's game directory.
#   ./scripts/build.sh [任务名]
# Set CARGO_TARGET_DIR to build outside the project (several tasks in parallel), CARGO_BUILD_JOBS
# (default 6) and BC_HORIZON_HOME. The shared vendor checkout is never written to: the build
# stages a private SDK tree in .build-sdk/<commit> (reflinks, so it costs no disk) and the project
# inside it, which is what `cargo horizon-mod` requires of a mod that pins a game checkout.
set -euo pipefail
source "$(dirname "$0")/env.sh" "${1:-}"
if (($#)); then shift; fi
[[ -d "$vendor/crates" ]] || { echo "No Horizon checkout at $vendor" >&2; exit 2; }
[[ $(git -C "$vendor" rev-parse HEAD) == "$sdk" ]] || { echo "$vendor is not at $sdk" >&2; exit 2; }
# The CLI must match the SDK it packs for: prefer the one IC2's prepare-sdk.sh builds in the checkout.
[[ -x "$vendor/target/debug/cargo-horizon-mod" ]] && export PATH="$vendor/target/debug:$PATH"
mkdir -p "$game"/{runtime,horizon-mods}

target=${CARGO_TARGET_DIR:-"$root/target/$task"}
mkdir -p "$target"
target=$(cd "$target" && pwd)
# The package is named after the manifest's id; the file in the game directory keeps one name.
id=$(sed -n 's/^id[[:space:]]*=[[:space:]]*"\(.*\)"/\1/p' "$root/horizon-mod.toml")
exec 9>"$target/.buildcraft-build.lock"
flock 9

# The private SDK tree: every tracked top-level entry of the checkout, copied once. Compiler
# output, the checkout's git data and other tasks' staging directories are left out.
tree=$root/.build-sdk/$sdk
if [[ ! -f "$tree/Cargo.toml" ]]; then
    mkdir -p "$tree"
    for entry in "$vendor"/* "$vendor"/.[!.]*; do
        name=${entry##*/}
        case $name in
            # Other tasks' staging directories (`mktemp -d "$vendor/.ic2-build-<task>-XXXXXX")`).
            target|.git|.ic2-*|.ae2-*|.bc-*|.build-*) continue ;;
        esac
        [[ -e $entry && ! -e $tree/$name ]] && cp -a --reflink=auto "$entry" "$tree/$name"
    done
fi

# A stable stage path per target lets repeated builds reuse Cargo's generated group workspace.
stage_id=$(printf '%s' "$target" | sha256sum | cut -c1-16)
stage="$tree/.build-mod-$task-$stage_id"
rm -rf -- "$stage"
trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage/target/horizon-mod"
# Cargo needs the generated group workspace and its members at one physical path.
# Link compiler output directories individually around that workspace.
for name in wasm32-unknown-unknown horizon-wasm std-artifacts release; do
    mkdir -p "$target/$name"
    ln -s "$target/$name" "$stage/target/horizon-mod/$name"
done
export CARGO_TARGET_DIR="$target"
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-6}
export RUSTUP_TOOLCHAIN=$rust
cp -r "$root"/{horizon-mod.toml,src,assets,data} "$stage/"
notices="$stage/assets/buildcraftlib/licenses"
mkdir -p "$notices"
install -m 644 "$root/LICENSE" "$notices/mpl-2.0.txt"
install -m 644 "$root/NOTICE.md" "$notices/notice.md"
install -m 644 "$root/LICENSES/BCCE-Localizations.txt" "$notices/bcce-localizations.txt"
install -m 644 "$root/LICENSES/Forestry.txt" "$notices/forestry.txt"
if [[ -f "$root/Cargo.lock" ]]; then
    cp "$root/Cargo.lock" "$stage/"
fi
sed 's|\.\./vendor/horizon-a397cae/crates/|../crates/|' "$root/Cargo.toml" > "$stage/Cargo.toml"
(
    cd "$stage"
    cargo horizon-mod build --wasm
    std="$game/runtime/horizon-wasm-std.wasm"
    cargo horizon-mod wasm-std "$std.tmp"
    mv "$std.tmp" "$std"
)
hmod="$stage/target/horizon-mod/$id.hmod"
changed=true
[[ -f "$game/horizon-mods/buildcraft.hmod" ]] && cmp -s "$hmod" "$game/horizon-mods/buildcraft.hmod" && changed=false
install -m 644 "$hmod" "$game/horizon-mods/buildcraft.hmod"
# A changed package is exported again. What the client exported it keeps under .horizon-cache, and
# it kept showing a package's old content there once (its item definitions): so the cache goes
# with the package that made it. Stop the client before building.
if $changed && [[ -d "$game/.horizon-cache" ]]; then
    rm -rf -- "$game/.horizon-cache"
fi
# The client copy carries the task's name, so a task only ever stops its own process.
if ! cmp -s "$horizon/horizon-client" "$game/runtime/horizon-client-bc-$task"; then
    cp --reflink=auto "$horizon/horizon-client" "$game/runtime/horizon-client-bc-$task"
fi
printf '%s\n' 'mod.buildcraft:true' > "$game/horizon-mods.txt"
printf '%s\n' "$game/horizon-mods/buildcraft.hmod" "$game/runtime/horizon-wasm-std.wasm"
