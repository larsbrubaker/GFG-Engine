# GFG-Engine

The engine and game systems every **Great Friends Games** game shares, in pure Rust. Games take
this repository as a git submodule; nothing here names a game.

| Crate | What it is |
|---|---|
| `gfg-math` | Deterministic math: exact facings (`Angle`) whose sines are the same on every machine, and the seeded generator (`Rng`) |
| `gfg-drive` | Movement input and the walker: floating touch stick, keys and gamepad into a deterministic walk |
| `gfg-combat` | A deterministic arena fight: weapons that pick their own targets, a swarm, salvage and a hold, a haven that heals and unloads |
| `gfg-scene` | A lean 3D scene renderer for phones: instanced shapes and textured glb models, sun and sky, follow camera, WebGL2-safe |
| `gfg-anim` | Animation runtime: skeletons, clips, poses, skin matrices, faces, reaching and aiming, procedural many-legged gaits whose legs keep clear of each other |
| `gfg-pathing` | Polygon pathing: MatterSlice's path finder and navigation meshes |
| `gfg-mcp` | The MCP server a developer's AI client uses to see, change and test a running game |

More moves here from XRPG in stages; the plan and its order are in the GreatFriendsGames
repository's `Docs/ENGINE_AUDIT.md`.

## Build

Install [Rust](https://rustup.rs) and [Git LFS](https://git-lfs.com) (test fixtures). Then:

```bash
git clone --recurse-submodules https://github.com/larsbrubaker/GFG-Engine.git
```

```bash
cd GFG-Engine && scripts/setup.sh
```

```bash
scripts/gates.sh
```

`scripts/setup.sh` links `libs/` to our libraries: to working checkouts in a `rust-apps` folder
beside this repository when there are any, else to the submodules.
