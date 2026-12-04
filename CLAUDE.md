# GFG-Engine

The shared engine for every Great Friends Games game (crates `gfg-*`). Games, starting with XRPG
and ObliterHex, take it as a submodule.

- **Nothing here names a game.** What is one game's is that game's data or code, in its repo.
- **Every crate builds for the browser** (`wasm32-unknown-unknown`); `scripts/gates.sh` checks it.
  The one exception is the art bridge `gfg-art`, a native developer tool no game crate depends on.
- **Deterministic where it touches simulation:** `f64` in a stable order, no `mul_add` (clippy
  refuses it), no wall clock, seeded randomness only.
- **No stubs, no weakened tests, no secrets, permissive licences only** (XRPG's CLAUDE.md says
  why; the same rules hold here).
- **Our libraries are submodules reached through `libs/`** (`scripts/setup.sh`): fix a gap in the
  library upstream, never work around it here. Stay on their latest versions.
- **Every file starts with a header** saying what it is and how it fits its neighbours.
- **Done** is `scripts/gates.sh` green.
