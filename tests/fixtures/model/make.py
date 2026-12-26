"""같은 로봇을 GLB, glTF, OBJ, FBX(이진·글)로 만든다. python make.py

뼈 2개로 움직이는 몸통 상자와 그림을 입힌 받침 상자. 폭 1m, 높이 1.7m, 깊이 1m다.
glTF는 cm로 만든 몸통을 0.01배 노드에 두고, FBX는 cm 단위에 Z축이 위다.
"""
import json, math, struct, zlib
from pathlib import Path

HERE = Path(__file__).parent
# 이름, 재질, 가장 작은 점, 가장 큰 점(cm, Y축이 위)
BODY = ("몸통", "몸", (-30, 10, -20), (30, 170, 20))
BASE = ("받침", "나무", (-50, 0, -50), (50, 10, 50))
QUADS = [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)]
NORMALS = [(-1, 0, 0), (1, 0, 0), (0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1)]
BONES = [("허리", 10), ("가슴", 90)]  # 이름, 높이(cm)
UV = [(0, 0), (1, 0), (1, 1), (0, 1)]  # 면마다 그림 전체
CLIPS = [("idle", 0.5), ("walk", 1.2)]


def corners(box):
    lo, hi = box[2], box[3]
    return [tuple((lo, hi)[i >> (2 - a) & 1][a] for a in range(3)) for i in range(8)]


def png():
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    rows = b"".join(b"\0" + bytes([150, 90 + 40 * (y % 2), 40] * 4) for y in range(4))
    head = struct.pack(">IIBBBBB", 4, 4, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b"")


def gltf(image):
    data, views, accessors = bytearray(), [], []

    def add(fmt, rows, kind, component, **more):
        while len(data) % 4:
            data.append(0)
        views.append({"buffer": 0, "byteOffset": len(data), "byteLength": len(rows) * struct.calcsize("<" + fmt)})
        for r in rows:
            data.extend(struct.pack("<" + fmt, *r))
        accessors.append({"bufferView": len(views) - 1, "componentType": component, "count": len(rows), "type": kind, **more})
        return len(accessors) - 1

    def mesh(box, scale, skinned):
        at = corners(box)
        pos = [tuple(c * scale for c in at[i]) for q in QUADS for i in q]
        span = {"min": [min(p[a] for p in pos) for a in range(3)], "max": [max(p[a] for p in pos) for a in range(3)]}
        attributes = {
            "POSITION": add("3f", pos, "VEC3", 5126, **span),
            "NORMAL": add("3f", [n for n in NORMALS for _ in range(4)], "VEC3", 5126),
            "TEXCOORD_0": add("2f", UV * 6, "VEC2", 5126),
        }
        if skinned:
            up = [int(p[1] > 90 * scale) for p in pos]
            attributes["JOINTS_0"] = add("4B", [(u, 0, 0, 0) for u in up], "VEC4", 5121)
            attributes["WEIGHTS_0"] = add("4f", [(1, 0, 0, 0)] * 24, "VEC4", 5126)
        tri = [(4 * f + i,) for f in range(6) for i in (0, 1, 2, 0, 2, 3)]
        return {"name": box[0], "primitives": [{"attributes": attributes, "indices": add("H", tri, "SCALAR", 5123), "material": int(not skinned)}]}

    meshes = [mesh(BODY, 1, True), mesh(BASE, 0.01, False)]
    # 메시 공간은 cm이고 뼈의 월드 행렬이 0.01배를 곱하므로, 여기서는 높이만 뺀다.
    inverse = [(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, -h, 0, 1) for _, h in BONES]
    skin = add("16f", inverse, "MAT4", 5126)
    animations = []
    for name, length in CLIPS:
        time = add("f", [(0,), (length,)], "SCALAR", 5126, min=[0], max=[length])
        turn = add("4f", [(0, 0, 0, 1), (0, 0.1, 0, 0.995)], "VEC4", 5126)
        animations.append({"name": name, "samplers": [{"input": time, "output": turn}], "channels": [{"sampler": 0, "target": {"node": 2, "path": "rotation"}}]})
    root = {
        "asset": {"version": "2.0", "generator": "make.py"},
        "scene": 0,
        "scenes": [{"nodes": [0, 3, 4]}],
        "nodes": [
            {"name": "뼈대", "scale": [0.01, 0.01, 0.01], "children": [1]},
            {"name": "허리", "translation": [0, 10, 0], "children": [2]},
            {"name": "가슴", "translation": [0, 80, 0]},
            {"name": "몸통", "mesh": 0, "skin": 0},
            {"name": "받침", "mesh": 1},
        ],
        "meshes": meshes,
        "skins": [{"joints": [1, 2], "inverseBindMatrices": skin}],
        "animations": animations,
        "materials": [
            {"name": "몸", "pbrMetallicRoughness": {"baseColorFactor": [0.4, 0.5, 0.6, 1]}},
            {"name": "나무", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}},
        ],
        "textures": [{"source": 0}],
        "images": [{"uri": "robot.png"}],
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"uri": "robot.bin", "byteLength": len(data)}],
    }
    dump = lambda v: json.dumps(v, ensure_ascii=False, separators=(",", ":")).encode()
    (HERE / "robot.gltf").write_bytes(dump(root))
    (HERE / "robot.bin").write_bytes(data)

    while len(data) % 4:
        data.append(0)
    views.append({"buffer": 0, "byteOffset": len(data), "byteLength": len(image)})
    root["images"] = [{"bufferView": len(views) - 1, "mimeType": "image/png"}]
    data += image + b"\0" * (-len(image) % 4)
    root["buffers"] = [{"byteLength": len(data)}]
    glb("robot.glb", root, data)


def glb(name, root, data):
    text = json.dumps(root, ensure_ascii=False, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    body = struct.pack("<I4s", len(text), b"JSON") + text + struct.pack("<I4s", len(data), b"BIN\0") + bytes(data)
    (HERE / name).write_bytes(struct.pack("<4sII", b"glTF", 2, 12 + len(body)) + body)


def marker():
    """면마다 색이 다른 상자. 앞(+Z) 빨강, 뒤 초록, 왼쪽(+X) 파랑, 오른쪽 노랑, 위 하양, 아래 검정."""
    colors = [(1, 1, 0), (0, 0, 1), (0, 0, 0), (1, 1, 1), (0, 1, 0), (1, 0, 0)]  # NORMALS의 순서
    at = corners(("", "", (-0.4, 0, -0.4), (0.4, 1.2, 0.4)))
    data, views, accessors, parts = b"", [], [], []
    for quad, normal in zip(QUADS, NORMALS):
        pos = [at[i] for i in quad]
        span = {"min": [min(p[a] for p in pos) for a in range(3)], "max": [max(p[a] for p in pos) for a in range(3)]}
        for rows, more in ((pos, span), ([normal] * 4, {})):
            views.append({"buffer": 0, "byteOffset": len(data), "byteLength": 48})
            accessors.append({"bufferView": len(views) - 1, "componentType": 5126, "count": 4, "type": "VEC3", **more})
            data += b"".join(struct.pack("<3f", *r) for r in rows)
        n = len(accessors)
        parts.append({"attributes": {"POSITION": n - 2, "NORMAL": n - 1}, "indices": 12, "material": len(parts)})
    views.append({"buffer": 0, "byteOffset": len(data), "byteLength": 12})
    accessors.append({"bufferView": 12, "componentType": 5123, "count": 6, "type": "SCALAR"})
    data += struct.pack("<6H", 0, 1, 2, 0, 2, 3)
    look = lambda c: {"pbrMetallicRoughness": {"baseColorFactor": [*c, 1], "metallicFactor": 0, "roughnessFactor": 1}}
    root = {
        "asset": {"version": "2.0", "generator": "make.py"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": "표식", "mesh": 0}],
        "meshes": [{"primitives": parts}],
        "materials": [look(c) for c in colors],
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"byteLength": len(data)}],
    }
    glb("marker.glb", root, data)


def ball():
    """깊이와 표면 방향을 계산으로 확인하는 구. 반지름 0.4m, 중심은 (0.2, 0.5, 0.1)이다."""
    around, down, data = 96, 48, b""
    at = lambda i, j: (
        math.sin(math.pi * j / down) * math.sin(2 * math.pi * i / around),
        math.cos(math.pi * j / down),
        math.sin(math.pi * j / down) * math.cos(2 * math.pi * i / around),
    )
    normal = [at(i, j) for j in range(down + 1) for i in range(around + 1)]
    pos = [tuple(c + 0.4 * v for c, v in zip((0.2, 0.5, 0.1), n)) for n in normal]
    span = {"min": [min(p[a] for p in pos) for a in range(3)], "max": [max(p[a] for p in pos) for a in range(3)]}
    quads = [(j * (around + 1) + i, around + 1) for j in range(down) for i in range(around)]
    tri = [n for a, w in quads for n in (a, a + w, a + w + 1, a, a + w + 1, a + 1)]
    data = b"".join(struct.pack("<3f", *r) for r in pos + normal) + struct.pack(f"<{len(tri)}H", *tri)
    size = 12 * len(pos)
    data += b"\0" * (-len(data) % 4)
    root = {
        "asset": {"version": "2.0", "generator": "make.py"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": "구", "mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1}, "indices": 2}]}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": len(pos), "type": "VEC3", **span},
            {"bufferView": 1, "componentType": 5126, "count": len(pos), "type": "VEC3"},
            {"bufferView": 2, "componentType": 5123, "count": len(tri), "type": "SCALAR"},
        ],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": size},
            {"buffer": 0, "byteOffset": size, "byteLength": size},
            {"buffer": 0, "byteOffset": size * 2, "byteLength": 2 * len(tri)},
        ],
        "buffers": [{"byteLength": len(data)}],
    }
    glb("ball.glb", root, data)


def walker():
    """1초에 앞(+Z)으로 1.3m 가는 모델. 발은 몸에 붙어 있고, 팔은 왼쪽(+X)으로 0.3m 갔다가 돌아온다."""
    data, views, accessors = b"", [], []

    def add(rows, kind, code="f", component=5126):
        nonlocal data
        views.append({"buffer": 0, "byteOffset": len(data), "byteLength": len(rows) * struct.calcsize(code * len(rows[0]))})
        data += b"".join(struct.pack("<" + code * len(r), *r) for r in rows)
        ends = {"min": [min(c) for c in zip(*rows)], "max": [max(c) for c in zip(*rows)]}
        accessors.append({"bufferView": len(views) - 1, "componentType": component, "count": len(rows), "type": kind, **ends})
        return len(accessors) - 1

    def box(name, lo, hi):
        at = corners(("", "", lo, hi))
        where = {"POSITION": add([at[i] for q in QUADS for i in q], "VEC3"), "NORMAL": add([n for n in NORMALS for _ in range(4)], "VEC3")}
        return {"name": name, "primitives": [{"attributes": where, "indices": add([(4 * f + i,) for f in range(6) for i in (0, 1, 2, 0, 2, 3)], "SCALAR", "H", 5123)}]}

    meshes = [box("발", (-0.25, 0, -0.125), (0.25, 0.25, 0.125)), box("팔", (-0.125, 0.5, -0.125), (0.125, 0.75, 0.125))]
    moves = [([(0,), (1,)], [(0, 0, 0), (0, 0, 1.3)]), ([(0,), (0.5,), (1,)], [(0, 0, 0), (0.3, 0, 0), (0, 0, 0)])]
    samplers = [{"input": add(time, "SCALAR"), "output": add(to, "VEC3")} for time, to in moves]
    root = {
        "asset": {"version": "2.0", "generator": "make.py"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": "몸", "mesh": 0, "children": [1]}, {"name": "팔", "mesh": 1}],
        "meshes": meshes,
        "animations": [{"name": "walk", "samplers": samplers, "channels": [{"sampler": i, "target": {"node": i, "path": "translation"}} for i in range(2)]}],
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"byteLength": len(data)}],
    }
    glb("walker.glb", root, data)


def obj():
    out, start = ["# make.py", "mtllib robot.mtl"] + ["vt %d %d" % uv for uv in UV], 1
    for box in (BODY, BASE):
        out += [f"o {box[0]}"] + ["v %g %g %g" % tuple(c / 100 for c in p) for p in corners(box)]
        out += [f"usemtl {box[1]}"] + ["f " + " ".join(f"{start + i}/{n + 1}" for n, i in enumerate(q)) for q in QUADS]
        start += 8
    (HERE / "robot.obj").write_bytes("\n".join(out + [""]).encode())
    (HERE / "robot.mtl").write_bytes("newmtl 몸\nKd 0.4 0.5 0.6\nnewmtl 나무\nKd 1 1 1\nmap_Kd robot.png\n".encode())


def node(name, *values, kids=()):
    return name, values, list(kids)


def fbx_tree():
    ids = iter(range(1000, 9999))
    objects, links = [], []

    def add(kind, name, cls, sub, kids=()):
        i = next(ids)
        objects.append(node(kind, i, (name, cls), sub, kids=kids))
        return i

    def props(*rows):
        return node("Properties70", kids=[node("P", *r) for r in rows])

    def vec(name, kind, *v):
        return (name, kind, "", "A", *map(float, v))

    zup = lambda p: (p[0], -p[2], p[1])
    material = {}
    for _, m, *_ in (BODY, BASE):
        material[m] = add("Material", m, "Material", "", [node("ShadingModel", "lambert"), props(("DiffuseColor", "Color", "", "A", 0.4, 0.5, 0.6))])
    texture = add("Texture", "그림", "Texture", "", [node("FileName", "C:\\work\\robot.png"), node("RelativeFilename", "robot.png")])
    video = add("Video", "그림", "Video", "Clip", [node("Type", "Clip"), node("Filename", "C:\\work\\robot.png"), node("RelativeFilename", "robot.png")])
    links += [("OP", texture, material["나무"], "DiffuseColor"), ("OO", video, texture)]
    geometry = []
    for box in (BODY, BASE):
        flat = [i if n < 3 else -i - 1 for q in QUADS for n, i in enumerate(q)]
        g = add("Geometry", box[0], "Geometry", "Mesh", [
            node("Vertices", [float(c) for p in corners(box) for c in zup(p)]),
            node("PolygonVertexIndex", flat),
            node("GeometryVersion", 124),
            node("LayerElementMaterial", 0, kids=[node("MappingInformationType", "AllSame"), node("ReferenceInformationType", "IndexToDirect"), node("Materials", [0])]),
            node("LayerElementUV", 0, kids=[node("Name", "UVMap"), node("MappingInformationType", "ByPolygonVertex"), node("ReferenceInformationType", "Direct"), node("UV", [float(c) for uv in UV * 6 for c in uv])]),
            node("Layer", 0, kids=[node("LayerElement", kids=[node("Type", t), node("TypedIndex", 0)]) for t in ("LayerElementMaterial", "LayerElementUV")]),
        ])
        m = add("Model", box[0], "Model", "Mesh", [node("Version", 232)])
        links += [("OO", m, 0), ("OO", g, m), ("OO", material[box[1]], m)]
        geometry.append(g)
    skin = add("Deformer", "", "Deformer", "Skin")
    links.append(("OO", skin, geometry[0]))
    parent, below, bones = 0, 0, []
    for n, (name, height) in enumerate(BONES):
        b = add("Model", name, "Model", "LimbNode", [node("Version", 232), props(vec("Lcl Translation", "Lcl Translation", 0, 0, height - below))])
        a = add("NodeAttribute", name, "NodeAttribute", "LimbNode", [node("TypeFlags", "Skeleton")])
        mine = [i for i, p in enumerate(corners(BODY)) if int(p[1] > 90) == n]
        world = [1.0, 0, 0, 0, 0, 1.0, 0, 0, 0, 0, 1.0, 0, 0, 0, float(height), 1.0]
        inverse = world[:14] + [-float(height), 1.0]
        c = add("Deformer", name, "SubDeformer", "Cluster", [node("Indexes", mine), node("Weights", [1.0] * len(mine)), node("Transform", [float(v) for v in inverse]), node("TransformLink", [float(v) for v in world])])
        links += [("OO", b, parent), ("OO", a, b), ("OO", c, skin), ("OO", b, c)]
        parent, below = b, height
        bones.append(b)
    second = 46186158000
    for name, length in CLIPS:
        end = round(length * second)
        times = [(k, "KTime", "Time", "", v) for k, v in (("LocalStart", 0), ("LocalStop", end), ("ReferenceStart", 0), ("ReferenceStop", end))]
        stack = add("AnimationStack", name, "AnimStack", "", [props(*times)])
        layer = add("AnimationLayer", "BaseLayer", "AnimLayer", "")
        values = add("AnimationCurveNode", "R", "AnimCurveNode", "", [props(("d|Z", "Number", "", "A", 0.0))])
        curve = add("AnimationCurve", "", "AnimCurve", "", [
            node("Default", 0.0), node("KeyVer", 4008), node("KeyTime", [0, end]), node("KeyValueFloat", [0.0, 11.5]),
            node("KeyAttrFlags", [24836]), node("KeyAttrDataFloat", [0.0, 0.0, 0.0, 0.0]), node("KeyAttrRefCount", [2]),
        ])
        links += [("OO", layer, stack), ("OO", values, layer), ("OP", values, bones[1], "Lcl Rotation"), ("OP", curve, values, "d|Z")]
    integer = lambda k, v: (k, "int", "Integer", "", v)
    settings = props(
        integer("UpAxis", 2), integer("UpAxisSign", 1), integer("FrontAxis", 1), integer("FrontAxisSign", -1),
        integer("CoordAxis", 0), integer("CoordAxisSign", 1), ("UnitScaleFactor", "double", "Number", "", 1.0),
    )
    return [
        node("FBXHeaderExtension", kids=[node("FBXHeaderVersion", 1003), node("FBXVersion", 7400), node("Creator", "make.py")]),
        node("GlobalSettings", kids=[node("Version", 1000), settings]),
        node("Objects", kids=objects),
        node("Connections", kids=[node("C", *c) for c in links]),
    ]


def fbx_text(tree, depth=0):
    out, tab = [], "\t" * depth

    def show(v):
        if isinstance(v, tuple):
            v = f"{v[1]}::{v[0]}"
        return f'"{v}"' if isinstance(v, str) else repr(v)

    for name, values, kids in tree:
        if values and isinstance(values[0], list):
            v = values[0]
            out += [f"{tab}{name}: *{len(v)} {{", f"{tab}\ta: " + ",".join(map(repr, v)), f"{tab}}}"]
            continue
        line = f"{tab}{name}: " + ", ".join(map(show, values[:4]))
        line += "".join("," + show(v) for v in values[4:])  # 실제 FBX처럼 값 사이는 띄우지 않는다
        out += [line + " {"] + fbx_text(kids, depth + 1) + [tab + "}"] if kids or name == "Properties70" or len(values) > 1 and isinstance(values[1], tuple) else [line]
    return out


def fbx_binary(tree):
    head = b"Kaydara FBX Binary  \0\x1a\0" + struct.pack("<I", 7400)

    def value(v):
        if isinstance(v, tuple):
            v = v[0] + "\0\1" + v[1]
        if isinstance(v, str):
            b = v.encode()
            return b"S" + struct.pack("<I", len(b)) + b
        if isinstance(v, list):
            code = "d" if isinstance(v[0], float) else "l" if max(map(abs, v)) >> 31 else "i"
            b = struct.pack(f"<{len(v)}{code.replace('l', 'q')}", *v)
            return code.encode() + struct.pack("<III", len(v), 0, len(b)) + b
        if isinstance(v, float):
            return b"D" + struct.pack("<d", v)
        return b"L" + struct.pack("<q", v)

    def write(nodes, at):
        out = b""
        for name, values, kids in nodes:
            v = b"".join(map(value, values))
            top = 13 + len(name.encode()) + len(v)
            inner = write(kids, at + len(out) + top) + b"\0" * 13 if kids else b""
            end = at + len(out) + top + len(inner)
            out += struct.pack("<IIIB", end, len(values), len(v), len(name.encode())) + name.encode() + v + inner
        return out

    body = write(tree, len(head))
    foot = b"\xfa\xbc\xab\x09\xd0\xc8\xd4\x66\xb1\x76\xfb\x83\x1c\xf7\x26\x7e" + b"\0" * 4
    return head + body + b"\0" * 13 + foot + struct.pack("<I", 7400) + b"\0" * 120 + b"\xf8\x5a\x8c\x6a\xde\xf5\xd9\x7e\xec\xe9\x0c\xe3\x75\x8f\x29\x0b"


if __name__ == "__main__":
    image = png()
    (HERE / "robot.png").write_bytes(image)
    gltf(image)
    marker()
    ball()
    walker()
    obj()
    tree = fbx_tree()
    (HERE / "robot.fbx").write_bytes(fbx_binary(tree))
    text = "\n".join(["; FBX 7.4.0 project file"] + fbx_text(tree) + [""])
    (HERE / "robot-text.fbx").write_bytes(text.encode())
