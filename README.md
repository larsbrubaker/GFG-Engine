# GFG-Engine

The engine and game systems every **Great Friends Games** game shares, in pure Rust. Games take
this repository as a git submodule; nothing here names a game.

| Crate | What it is |
|---|---|
| `gfg-math` | Deterministic math: exact facings (`Angle`) whose sines are the same on every machine, and the seeded generator (`Rng`) |
| `gfg-drive` | Movement input and the walker: floating touch stick, a phone's tilt and swipes, keys and gamepad into a deterministic walk |
| `gfg-combat` | A deterministic arena fight: weapons that pick their own targets, a swarm, salvage and a hold, a haven that heals and unloads |
| `gfg-scene` | A lean 3D scene renderer for phones: instanced shapes (box, cylinder, dome, sphere, hexagonal prism) and textured glb models, sun and sky, an optional anime cel style with inverted-hull outlines, follow camera, WebGL2-safe |
| `gfg-toy` | The toy-box look: shadowed wood, brass and lacquer, glass marbles that refract the scene, bevelled 3D letters cut from a font and the bouncy timings they move with, split screen, WebGL2-safe |
| `gfg-anim` | Animation runtime: skeletons, clips, poses, skin matrices, faces, reaching and aiming, procedural many-legged gaits whose legs keep clear of each other |
| `gfg-pathing` | Polygon pathing: MatterSlice's path finder and navigation meshes |
| `gfg-pad` | Phones as controllers: rooms, seats, QR codes and the link through the games' site, in a browser or on a desktop |
| `gfg-net` | Playing with friends on their own screens: every device runs the whole game and only hands travel, each player is answered at once, latecomers and lost connections catch up, and a friend's device goes on when the host leaves. A game implements one trait, and tests itself with the crate's `kit` of slow connections |
| `gfg-stamp` | A number for a build script that is the same only for the same sources, so that friends know they have the same game |
| `gfg-page` | What a game's web page asks of the browser: sounds made on the spot with nothing to download, buzzing, the motion sensor, sending a link, whether it is a phone |
| `gfg-mcp` | The MCP server a developer's AI client uses to see, change and test a running game |
| `gfg-stage` | A game with no window played through that server: offscreen pictures, contact sheets, tool arguments |
| `gfg-art` | The developer's art tool (native only): concept images, Meshy models baked to game meshes in Blender, mesh reduction, check pictures, and the origin records that say how each file was made. Its Blender scripts (`blender/`) are carried unchanged from XRPG, comments and all, so the hashes recorded by bakes stay true; XRPG's mentions go at their next rebake. It reads keys only from `--env-file` |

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

`scripts/games.sh` finds the games that build beside this repository and runs each one's own gates
against this engine; CI does it on every change. A game still chooses when it moves to a newer engine.

`scripts/setup.sh` links `libs/` to our libraries: to working checkouts in a `rust-apps` folder
beside this repository when there are any, else to the submodules.
