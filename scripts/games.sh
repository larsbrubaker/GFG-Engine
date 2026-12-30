#!/usr/bin/env bash
# Tests the games against this engine, as it is in this checkout. CI does it on every change
# (.github/workflows/games.yml), so a change made for one game that breaks another shows at once.
# It moves no game to a new engine and releases nothing: each game still chooses its own.
#
#   games.sh --list               the games, as a JSON list of owner/name (a CI matrix)
#   games.sh --fetch <owner/name> put that game, and what it builds with, beside this checkout
#   games.sh <owner/name>         do that, then run the game's own scripts/gates.sh
#
# Nothing here names a game, and there is no list to keep: a game is any public repository of
# $GFG_OWNER whose Cargo.toml takes a crate from GFG-Engine, and it must have a scripts/gates.sh. A
# private repository is not found and not tested.
#
# A game takes the engine and the libraries from beside its own folder (../<name>), or from
# submodules through links in its libs/. Either way it is built here with the checkouts beside this
# one (a libs/ is linked to them, whatever the game's submodules are pinned to). Whichever are
# missing are fetched: the game at its newest commit, the libraries this repository pins as
# submodules at those pins, and any other the game asks for at its newest commit. One that is
# already there is used as it is. So run it from a checkout with an empty folder around it, unless
# the working copies beside it are what you mean to test.
#
# Needs git and cargo, the game's gates need node, and --list needs gh (signed in) and jq.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BESIDE="$(dirname "$ROOT")"
OWNER="${GFG_OWNER:-larsbrubaker}"

die() {
    echo "games: $*" >&2
    exit 1
}

# One file of a repository's default branch; nothing when it isn't there. Any other failure stops
# the run, so a game is never left out because GitHub was slow to answer.
file_of() {
    local answer
    if answer="$(gh api -H 'Accept: application/vnd.github.raw' "repos/$1/contents/$2" 2>&1)"; then
        printf '%s\n' "$answer"
    elif [[ "$answer" != *"HTTP 404"* ]]; then
        die "cannot read $2 of $1: $answer"
    fi
}

list() {
    local repos repo manifest gates games=()
    repos="$(gh api --paginate "users/$OWNER/repos?type=owner&per_page=100" \
        --jq '.[] | select((.archived or .fork or .private) | not) | .full_name')"
    for repo in $repos; do
        manifest="$(file_of "$repo" Cargo.toml)"
        [[ "$manifest" == *'/GFG-Engine/crates/'* ]] || continue
        gates="$(file_of "$repo" scripts/gates.sh)"
        [[ -n "$gates" ]] || die "$repo uses the engine but has no scripts/gates.sh to test it with"
        games+=("$repo")
    done
    [[ ${#games[@]} -gt 0 ]] || die "found no game of $OWNER's that uses the engine"
    printf '%s\n' "${games[@]}" | jq -R . | jq -cs .
}

# Fetches one commit (or HEAD, the newest) of a repository into a folder beside this one.
fetch() {
    local url="$1" commit="$2" dir="$BESIDE/$3"
    if [[ ! -e "$dir" ]]; then
        git init -q "$dir"
        git -C "$dir" fetch -q --depth 1 "$url" "$commit" || die "cannot fetch $url at $commit"
        git -C "$dir" -c advice.detachedHead=false checkout -q --detach FETCH_HEAD
    fi
    echo "  $3 at $(git -C "$dir" log -1 --format='%h %s')"
}

# The names of what a game's Cargo.toml takes from outside it.
taken() {
    sed -nE 's#.*path *= *"(\.\./|libs/)([A-Za-z0-9_][A-Za-z0-9._-]*)[/"].*#\2#p' "$1/Cargo.toml" | sort -u
}

# For a game that reaches its libraries through libs/: makes each of its submodules' links there lead
# to the checkout beside it. A game may commit those links (leading to its own submodules), so one
# that leads elsewhere is changed; anything in libs/ that is not a link is left, and stops the run.
link() {
    local path name
    grep -q 'path *= *"libs/' "$1/Cargo.toml" || return 0
    mkdir -p "$1/libs"
    while read -r _ path; do
        name="$(basename "$path")"
        [[ -e "$BESIDE/$name" ]] || die "$(basename "$1") has a submodule $name that was not fetched"
        [[ -L "$1/libs/$name" || ! -e "$1/libs/$name" ]] || die "$1/libs/$name is not a link"
        ln -sfn "$BESIDE/$name" "$1/libs/$name"
    done < <(git config -f "$1/.gitmodules" --get-regexp '^submodule\..*\.path$')
}

beside() {
    local repo="$1" game path url name
    [[ "$repo" =~ ^[A-Za-z0-9-]+/[A-Za-z0-9_][A-Za-z0-9._-]*$ ]] || die "a game is owner/name, not $repo"
    [[ "$(basename "$ROOT")" == GFG-Engine ]] || die "this checkout's folder must be called GFG-Engine"
    game="${repo#*/}"
    echo "== what is tested"
    echo "  GFG-Engine at $(git -C "$ROOT" log -1 --format='%h %s')"
    fetch "https://github.com/$repo.git" HEAD "$game"
    while read -r _ path; do
        url="$(git config -f "$ROOT/.gitmodules" --get "submodule.$path.url")"
        fetch "$url" "$(git -C "$ROOT" rev-parse "HEAD:$path")" "$path"
    done < <(git config -f "$ROOT/.gitmodules" --get-regexp '^submodule\..*\.path$')
    # What else the game takes: the folder in each "../<folder>" or "libs/<folder>" path.
    while read -r name; do
        [[ -e "$BESIDE/$name" ]] || fetch "https://github.com/$OWNER/$name.git" HEAD "$name"
    done < <(taken "$BESIDE/$game")
    link "$BESIDE/$game"
}

check() {
    beside "$1"
    cd "$BESIDE/${1#*/}"
    # The Rust this repository pins, not whichever is newest today: only a change here, or in the
    # game, may turn the check red. Set RUSTUP_TOOLCHAIN to test with another.
    RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-$(sed -n 's/^channel *= *"\(.*\)"$/\1/p' "$ROOT/rust-toolchain.toml")}"
    [[ -n "$RUSTUP_TOOLCHAIN" ]] || die "rust-toolchain.toml names no channel"
    export RUSTUP_TOOLCHAIN
    echo "  with $(rustc --version)"
    scripts/gates.sh
}

case "${1:-}" in
    --list) [[ $# -eq 1 ]] || die "--list takes nothing more"; list ;;
    --fetch) [[ $# -eq 2 ]] || die "--fetch takes one game"; beside "$2" ;;
    "" | -*) die "usage: games.sh --list | games.sh [--fetch] <owner/name>" ;;
    *) [[ $# -eq 1 ]] || die "one game at a time"; check "$1" ;;
esac
