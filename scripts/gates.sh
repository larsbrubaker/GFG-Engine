#!/usr/bin/env bash
# The gate run for GFG-Engine: the one command that must pass before anything lands on main, and what
# CI runs. Each step is timed; the first failure stops the run.
#   fmt     cargo fmt --check for every member (never our libraries in libs/)
#   clippy  cargo clippy --workspace --all-targets -- -D warnings
#   tests   cargo test --workspace
#   wasm    cargo build --target wasm32-unknown-unknown --workspace --exclude gfg-art: every GFG
#           crate but the native art bridge runs in a browser, so a crate that stops building
#           there fails here, not in a game's web build
# Usage: scripts/gates.sh   (run scripts/setup.sh once first, so libs/ resolves)
set -euo pipefail
cd "$(dirname "$0")/.."

step() {
    local name="$1"; shift
    local start=$SECONDS
    echo "== $name"
    "$@"
    echo "   $name passed in $((SECONDS - start))s"
}

members=$(cargo metadata --no-deps --format-version 1 \
    | python3 -c 'import json,sys; print(" ".join("-p "+p["name"] for p in json.load(sys.stdin)["packages"]))')
# shellcheck disable=SC2086
step fmt cargo fmt --check $members
step clippy cargo clippy --workspace --all-targets -- -D warnings
step tests cargo test --workspace
step wasm cargo build --target wasm32-unknown-unknown --workspace --exclude gfg-art
echo "gates: all passed"
