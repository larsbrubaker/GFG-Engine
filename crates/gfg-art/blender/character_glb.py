# Writes a rigged character as a glb in plain Python and numpy, never through Blender's exporter,
# which turns the bones: the body's nodes, skin joints, inverse binds and clips copied byte for
# byte from the body's own glb, with the character's one mesh and its three textures in place of
# the body's meshes. Bones of the body's near tier stay in the skin, unweighted by this mesh, so
# every clip and socket finds its joint. Used by bake_character.py.

import json
import struct


def write(body, name, mesh, images, path, near=False):
    """`mesh` holds numpy arrays in glTF's frame: position, normal, tangent (4), uv, joints,
    weights, indices, and for a body with regions each vertex's `region` and the
    `region_names` in id order; `images` is {"colour": png bytes, "normal": ..., "orm": ...}."""
    g = body.json
    blob, views, accessors, taken = bytearray(), [], [], {}

    def view(data, target=None):
        blob.extend(b"\0" * (-len(blob) % 4))
        views.append(dict({"buffer": 0, "byteOffset": len(blob), "byteLength": len(data)},
                          **({"target": target} if target else {})))
        blob.extend(data)
        return len(views) - 1

    def add(array, component, kind, target, **extra):
        accessors.append(dict({"bufferView": view(array.tobytes(), target),
                               "componentType": component, "count": len(array), "type": kind},
                              **extra))
        return len(accessors) - 1

    def copied(index):
        if index not in taken:
            a = dict(g["accessors"][index])
            v = g["bufferViews"][a["bufferView"]]
            if "byteStride" in v:
                raise ValueError("the body's clips are interleaved, which this writer never reads")
            start = v.get("byteOffset", 0)
            a["bufferView"] = view(body.bin[start:start + v["byteLength"]])
            accessors.append(a)
            taken[index] = len(accessors) - 1
        return taken[index]

    p = mesh["position"].astype("<f4")
    attributes = {
        "POSITION": add(p, 5126, "VEC3", 34962, min=p.min(0).tolist(), max=p.max(0).tolist()),
        "NORMAL": add(mesh["normal"].astype("<f4"), 5126, "VEC3", 34962),
        "TANGENT": add(mesh["tangent"].astype("<f4"), 5126, "VEC4", 34962),
        "TEXCOORD_0": add(mesh["uv"].astype("<f4"), 5126, "VEC2", 34962),
        "JOINTS_0": add(mesh["joints"].astype("<u2"), 5123, "VEC4", 34962),
        "WEIGHTS_0": add(mesh["weights"].astype("<f4"), 5126, "VEC4", 34962),
    }
    drawn = {"name": name}
    if "region" in mesh:
        # One float a vertex, as Blender's exporter writes a body's; the names ride along for the
        # fit of a piece that covers one (body_dims.py).
        attributes["_REGION"] = add(mesh["region"].astype("<f4"), 5126, "SCALAR", 34962)
        drawn["extras"] = {"regions": mesh["region_names"]}
    flat = mesh["indices"].astype("<u4").reshape(-1)
    indices = add(flat, 5125, "SCALAR", 34963)

    skin = dict(g["skins"][0])
    skin["inverseBindMatrices"] = copied(skin["inverseBindMatrices"])
    skin["name"] = name
    skin.pop("extras", None)
    clips = []
    for clip in g.get("animations", ()):
        clips.append(dict(clip, samplers=[dict(s, input=copied(s["input"]),
                                               output=copied(s["output"]))
                                          for s in clip["samplers"]]))
    # The node drawing the far mesh draws the character; one drawing any other mesh is dropped.
    dropped = {i for i, n in enumerate(g["nodes"]) if n.get("mesh", 0) != 0}
    if dropped & set(skin["joints"]):
        raise ValueError("the body's skin names a node that draws a mesh")
    place = {old: new for new, old in enumerate(i for i in range(len(g["nodes"]))
                                               if i not in dropped)}
    nodes = []
    for old in place:
        node = dict(g["nodes"][old])
        if "mesh" in node:
            node.update(mesh=0, name=name)
        if "children" in node:
            node["children"] = [place[c] for c in node["children"] if c in place]
        nodes.append(node)
    skin["joints"] = [place[j] for j in skin["joints"]]
    if "skeleton" in skin:
        skin["skeleton"] = place[skin["skeleton"]]
    for clip in clips:
        clip["channels"] = [dict(c, target=dict(c["target"], node=place[c["target"]["node"]]))
                            for c in clip["channels"]]
    pictures = [{"name": f"{name}_{key}", "mimeType": "image/png", "bufferView": view(images[key])}
                for key in ("colour", "normal", "orm")]
    out = {
        "asset": {"generator": "gfg-art bake_character.py", "version": "2.0"},
        "scene": 0,
        "scenes": [dict(s, nodes=[place[n] for n in s["nodes"] if n in place])
                   for s in g["scenes"]],
        "nodes": nodes, "animations": clips, "skins": [skin],
        "meshes": [dict(drawn, primitives=[{"attributes": attributes, "indices": indices,
                                            "material": 0}])],
        "materials": [{"name": name.split(".")[0], "doubleSided": True,
                       "normalTexture": {"index": 1}, "occlusionTexture": {"index": 2},
                       "pbrMetallicRoughness": {"baseColorTexture": {"index": 0},
                                                "metallicRoughnessTexture": {"index": 2}}}],
        "samplers": [{"magFilter": 9729, "minFilter": 9987}],
        "textures": [{"sampler": 0, "source": i} for i in range(3)], "images": pictures,
        "accessors": accessors, "bufferViews": views, "buffers": [{"byteLength": 0}],
    }
    blob.extend(b"\0" * (-len(blob) % 4))
    out["buffers"][0]["byteLength"] = len(blob)
    text = json.dumps(out, separators=(",", ":"), sort_keys=True).encode()
    text += b" " * (-len(text) % 4)
    with open(path, "wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, 28 + len(text) + len(blob)))
        f.write(struct.pack("<I4s", len(text), b"JSON") + text)
        f.write(struct.pack("<I4s", len(blob), b"BIN\0") + bytes(blob))
    return 28 + len(text) + len(blob)
