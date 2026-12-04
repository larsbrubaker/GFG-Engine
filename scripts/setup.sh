#!/usr/bin/env bash
# Makes libs/: one link per library submodule (.gitmodules lists them), so the workspace's
# `libs/<name>` paths resolve. Safe to run again.
#
# Each link goes to a working checkout of the library when one is found in a `rust-apps` folder
# beside this repository or beside any folder above it (on Lars's machine,
# ~/Development/rust-apps), so an upstream fix is usable before it is pushed and pinned; else to
# the submodule, which `git submodule update --init` checks out first. The link names the
# folder by its real absolute path: a game that takes GFG as a submodule links the same
# libraries the same way, so both resolve to one folder and Cargo sees one copy of each.
#
# Usage: scripts/setup.sh            GFG_LIBS=pinned scripts/setup.sh  (always the submodules)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
mkdir -p libs

working_copy() {
    [ "${GFG_LIBS:-}" != pinned ] || return 1
    local dir="$ROOT"
    while [ "$dir" != "/" ]; do
        dir="$(dirname "$dir")"
        if [ -f "$dir/rust-apps/$1/Cargo.toml" ]; then
            (cd "$dir/rust-apps/$1" && pwd -P)
            return 0
        fi
    done
    return 1
}

git config -f .gitmodules --get-regexp '^submodule\..*\.path$' | while read -r _ path; do
    name="$(basename "$path")"
    if target="$(working_copy "$name")"; then
        echo "  $name: working checkout $target"
    else
        [ -f "$path/Cargo.toml" ] || git submodule update --init "$path"
        target="$(cd "$path" && pwd -P)"
        echo "  $name: submodule $target"
    fi
    ln -sfn "$target" "libs/$name"
done
