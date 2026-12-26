# SPDX-License-Identifier: GPL-3.0-or-later
"""Asset Studio가 Blender 안에서 실행하는 스크립트. 앱과는 job.json과 result.json으로만 이야기한다.

blender -b --factory-startup --disable-autoexec --offline-mode --python-exit-code 1
        -P run.py -- job.json
"""

import json
import sys
from pathlib import Path

import bpy
import numpy

SCHEMA = "asset-studio/blender-job@1"
FPS = (24, 25, 30, 50, 60, 120)


def load(path):
    name, kind = str(path), path.suffix.lower()
    if kind == ".gltf":
        done = bpy.ops.import_scene.gltf(filepath=name, disable_bone_shape=True)
    elif kind == ".fbx":
        done = bpy.ops.wm.fbx_import(filepath=name, anim_offset=0)
    elif kind == ".obj":
        done = bpy.ops.wm.obj_import(filepath=name)
    else:
        raise ValueError(f"읽지 못하는 형식입니다: {kind}")
    if "FINISHED" not in done:
        raise ValueError("Blender가 파일을 읽지 못했습니다")


def curves():
    for action in bpy.data.actions:
        for layer in action.layers:
            for strip in layer.strips:
                for bag in strip.channelbags:
                    yield from bag.fcurves


def keys(curve, name):
    out = numpy.empty(len(curve.keyframe_points) * 2, numpy.float32)
    curve.keyframe_points.foreach_get(name, out)
    return out


def fit_frames():
    """모든 키가 프레임에 놓이는 가장 느린 빠르기로 맞춘다. 저장할 때 프레임 사이의 키는 잘린다."""
    render = bpy.context.scene.render
    now = render.fps / render.fps_base
    times = [keys(c, "co")[::2] / now for c in curves()]
    if not times:
        return
    times = numpy.unique(numpy.concatenate(times))

    def fits(fps):
        return numpy.abs(times * fps - numpy.round(times * fps)).max() < 0.01

    fps = next(filter(fits, FPS), FPS[-1])
    for curve in curves():
        for name in ("co", "handle_left", "handle_right"):
            moved = keys(curve, name)
            moved[::2] *= fps / now
            if name == "co":
                # 끝이 28.999가 되면 마지막 프레임이 빠진다.
                near = numpy.round(moved[::2])
                moved[::2] = numpy.where(abs(moved[::2] - near) < 0.01, near, moved[::2])
            curve.keyframe_points.foreach_set(name, moved)
        curve.update()
    render.fps, render.fps_base = fps, 1


def convert(folder, input, output):
    """모델을 GLB로 바꾸고, Blender가 읽은 것을 센다."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    load(folder / input)
    fit_frames()
    meshes = {o.data for o in bpy.context.scene.objects if o.type == "MESH"}
    for mesh in meshes:
        mesh.calc_loop_triangles()
    seen = {
        "meshes": len(meshes),
        "vertices": sum(len(m.vertices) for m in meshes),
        "faces": sum(len(m.polygons) for m in meshes),
        "triangles": sum(len(m.loop_triangles) for m in meshes),
        "materials": sorted(m.name for m in bpy.data.materials),
        "bones": sum(len(a.bones) for a in bpy.data.armatures),
        "clips": sorted(a.name for a in bpy.data.actions),
    }
    bpy.ops.export_scene.gltf(
        filepath=str(folder / output),
        export_format="GLB",
        export_animation_mode="ACTIONS",
        export_anim_slide_to_zero=True,
    )
    return {"seen": seen}


# 할 수 있는 일과, 그 일이 받는 값.
KINDS = {"convert": (convert, {"input", "output"})}


def main(path):
    job = json.loads(path.read_text(encoding="utf-8"))
    if job.pop("schema", None) != SCHEMA:
        raise ValueError("모르는 job.json입니다")
    kind = job.pop("kind", None)
    if kind not in KINDS:
        raise ValueError(f"모르는 일입니다: {kind}")
    work, names = KINDS[kind]
    if set(job) != names:
        raise ValueError(f"모르거나 빠진 값이 있습니다: {sorted(set(job) ^ names)}")
    for name in job.values():
        if not (path.parent / name).resolve().is_relative_to(path.parent):
            raise ValueError(f"작업 폴더 밖을 가리킵니다: {name}")
    return work(path.parent, **job)


job_file = Path(sys.argv[sys.argv.index("--") + 1]).resolve()
try:
    result = main(job_file)
except Exception as e:
    result = {"error": str(e).strip()}
text = json.dumps({"schema": SCHEMA, **result}, ensure_ascii=False)
job_file.with_name("result.json").write_text(text, encoding="utf-8")
sys.exit("error" in result)
