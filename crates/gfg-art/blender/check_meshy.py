# Blender's check picture of a generated item: the baked game mesh beside the full-detail
# original it was baked from, so the bake's loss (holes, seams, wrong colour) shows at a glance.
# Run only by `xrpg-art meshy check` (crates/xrpg-art/src/meshy_bake.rs), which passes after
# Blender's `--`: `--out <png>` (staged), `--original <glb>`, `--baked <glb>`, `--longest-side
# <metres>` and `--front <axis>` (the recipe's `front`). The original is placed as bake_meshy.py
# places it (`imported`, `normalised`); the baked mesh is read back from its glb, so the picture
# shows what ships. Both are turned so the item's front faces +Y, toward the camera. The two
# stand side by side, the baked one on the left (check_gear's camera looks from +Y, so +X is on
# the viewer's left), or, for an item wider than it is tall, one above the other, the baked one
# below; staged, lit and rendered as `check_gear.py` renders a gear piece (its `stage` and
# `render`, the inventory window's light).

import math
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bpy  # noqa: E402
from mathutils import Matrix, Vector  # noqa: E402

import bake_common as bc  # noqa: E402
import bake_meshy as bm  # noqa: E402
import check_gear as cg  # noqa: E402

# The gap between the two, as a share of the item's longest side.
GAP = 0.15

# The turn that brings each front axis round to +Y.
TURNS = {
    "+y": Matrix.Identity(4),
    "-y": Matrix.Rotation(math.pi, 4, "Z"),
    "+x": Matrix.Rotation(math.pi / 2.0, 4, "Z"),
    "-x": Matrix.Rotation(-math.pi / 2.0, 4, "Z"),
    "+z": Matrix.Rotation(-math.pi / 2.0, 4, "X"),
    "-z": Matrix.Rotation(math.pi / 2.0, 4, "X"),
}


def main():
    try:
        given = bm.args()
        out = bc.out_path("meshy_item.blender.png")
        size = float(given["longest-side"])
        bc.clear_scene()
        original = bm.imported(given["original"], "original")
        bm.normalised(original, size)
        baked = bm.imported(given["baked"], "baked")
        turn = TURNS[given["front"]]
        for obj in (original, baked):
            obj.data.transform(turn)
        low, high = bm.bounds(original)
        extent = high - low
        # Side by side along X for an item standing taller than it is wide, else stacked in Z.
        axis = 0 if extent.x <= extent.z else 2
        step = Vector((0.0, 0.0, 0.0))
        step[axis] = (extent[axis] + GAP * size) * 0.5
        # +X shows on the viewer's left and +Z above: the baked one goes left, or below.
        baked_sign = 1.0 if axis == 0 else -1.0
        for obj, sign in ((baked, baked_sign), (original, -baked_sign)):
            obj.data.transform(Matrix.Translation(step * sign))
            obj.data.update()
        # The stage frames by each object's bounds, which follow its mesh only once the scene is
        # updated.
        bpy.context.view_layer.update()
        objects = [baked, original]
        cg.stage(objects, lift=0.12, reach=2.6)
        os.makedirs(os.path.dirname(out), exist_ok=True)
        cg.render(out, (cg.SIDE, cg.SIDE))
    except Exception as error:  # the picture fails with why, never half a picture
        print("check_meshy.py failed:", repr(error), file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
