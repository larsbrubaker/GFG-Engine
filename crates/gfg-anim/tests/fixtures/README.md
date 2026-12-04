# Test fixtures

Two shipped character bodies, so the animation tests run against a real rig and real clips (the
138-bone human with its limb twists in two tiers, and a slim body with its clips):

- `body_human_heavy.glb`
- `body_elf_slim.glb`

They are copies of the bodies in XRPG's `assets/meshes/` (Lars's own art, made for Lionbane).
A test that needs a real body reads one of these, never a game's asset folder.
