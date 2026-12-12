#!/usr/bin/env bash
# Host tests of the model tools (the expression interpreter, the variable model evaluator and the
# offline bake): `rustc --test tests/models.rs`. They time nothing, so they run on any machine.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
out=${BC_TEST_DIR:-"$root/.build-test"}
mkdir -p "$out"
rustc +1.99.1 --edition 2024 --test "$root/tests/models.rs" -o "$out/models-tests"
"$out/models-tests"
