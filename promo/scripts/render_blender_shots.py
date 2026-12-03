#!/usr/bin/env python3
"""Render three studio 3D Jiange promo shots in Blender 5.2.3 LTS (Metal EEVEE).

Usage:
  /Applications/Blender.app/Contents/MacOS/Blender --background --python render_blender_shots.py
  Optional env: BLENDER_SHOT=phone_to_mac|duo_unfold|all_platforms|all
"""

import math
import os
import shutil
import subprocess
import sys
from pathlib import Path

import bpy
import bmesh
from mathutils import Euler, Vector

ROOT = Path("/Users/kayshen/Workspace/ZSeven-W/jiange/promo")
UI_DIR = ROOT / "ui_captures"
OUT_DIR = ROOT / "blender"
FRAMES_BASE = ROOT / "blender_frames"
OUT_DIR.mkdir(parents=True, exist_ok=True)
FRAMES_BASE.mkdir(parents=True, exist_ok=True)


def clear_scene() -> None:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    for col in list(bpy.data.collections):
        bpy.data.collections.remove(col)


def configure_render(fps: int = 30, samples: int = 32) -> bpy.types.Scene:
    scene = bpy.context.scene
    scene.render.engine = "BLENDER_EEVEE"
    if hasattr(scene, "eevee"):
        eevee = scene.eevee
        if hasattr(eevee, "taa_render_samples"):
            eevee.taa_render_samples = samples
        if hasattr(eevee, "use_gtao"):
            eevee.use_gtao = True
        if hasattr(eevee, "use_shadows"):
            eevee.use_shadows = True
    scene.render.resolution_x = 1920
    scene.render.resolution_y = 1080
    scene.render.resolution_percentage = 100
    scene.render.fps = fps
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.view_settings.view_transform = "Standard"
    scene.view_settings.look = "None"
    scene.view_settings.exposure = 0.0
    return scene


def setup_studio_world(scene: bpy.types.Scene, bg_rgb=(0.945, 0.955, 0.975)) -> None:
    world = bpy.data.worlds.new("JiangeStudioWorld")
    scene.world = world
    world.use_nodes = True
    nt = world.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputWorld")
    bg = nt.nodes.new("ShaderNodeBackground")
    bg.inputs["Color"].default_value = (*bg_rgb, 1.0)
    bg.inputs["Strength"].default_value = 0.95
    nt.links.new(bg.outputs["Background"], out.inputs["Surface"])


def make_pbr_mat(name: str, color, metallic: float = 0.0, roughness: float = 0.4, specular: float = 0.5):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = (*color, 1.0)
    bsdf.inputs["Metallic"].default_value = metallic
    bsdf.inputs["Roughness"].default_value = roughness
    if "Specular IOR Level" in bsdf.inputs:
        bsdf.inputs["Specular IOR Level"].default_value = specular
    return mat


def make_video_screen_mat(name: str, video_path: Path, frame_offset: int = 0):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    bsdf = nt.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = (0.02, 0.02, 0.02, 1.0)
    bsdf.inputs["Metallic"].default_value = 0.0
    bsdf.inputs["Roughness"].default_value = 0.07
    if "Specular IOR Level" in bsdf.inputs:
        bsdf.inputs["Specular IOR Level"].default_value = 0.14

    tex = nt.nodes.new("ShaderNodeTexImage")
    img = bpy.data.images.load(str(video_path), check_existing=True)
    img.source = "MOVIE"
    tex.image = img
    tex.extension = "CLIP"
    tex.interpolation = "Linear"
    iu = tex.image_user
    iu.use_auto_refresh = True
    iu.use_cyclic = False
    iu.frame_duration = max(1, getattr(img, "frame_duration", 300) or 300)
    iu.frame_start = 1
    iu.frame_offset = frame_offset

    if "Emission Color" in bsdf.inputs:
        nt.links.new(tex.outputs["Color"], bsdf.inputs["Emission Color"])
        bsdf.inputs["Emission Strength"].default_value = 1.02
    elif "Emission" in bsdf.inputs:
        nt.links.new(tex.outputs["Color"], bsdf.inputs["Emission"])
        bsdf.inputs["Emission Strength"].default_value = 1.02
    return mat


def add_area_light(name: str, loc, rot_deg, energy: float, size: float, color=(1.0, 1.0, 1.0)):
    ld = bpy.data.lights.new(name=name, type="AREA")
    ld.energy = energy
    ld.size = size
    ld.color = color
    obj = bpy.data.objects.new(name, ld)
    bpy.context.scene.collection.objects.link(obj)
    obj.location = loc
    obj.rotation_euler = Euler(tuple(math.radians(a) for a in rot_deg), "XYZ")
    return obj


def setup_studio_lights():
    add_area_light("KeyLight", (-3.8, -4.4, 4.8), (52, 0, -38), energy=950.0, size=6.0, color=(1.0, 0.985, 0.96))
    add_area_light("FillLight", (4.2, -3.2, 3.6), (58, 0, 46), energy=460.0, size=7.5, color=(0.90, 0.95, 1.0))
    add_area_light("RimLight", (0.2, 4.6, 3.8), (122, 0, 180), energy=540.0, size=5.5, color=(0.98, 0.99, 1.0))


def add_studio_floor(desk_color=(0.92, 0.935, 0.96), roughness=0.45, wood_accent=False):
    bpy.ops.mesh.primitive_plane_add(size=40.0, location=(0.0, 2.0, 0.0))
    floor = bpy.context.active_object
    floor.name = "StudioFloor"
    if wood_accent:
        mat = make_pbr_mat("WarmOakDesk", (0.79, 0.71, 0.61), metallic=0.0, roughness=0.48, specular=0.32)
    else:
        mat = make_pbr_mat("StudioMineralPlinth", desk_color, metallic=0.02, roughness=roughness, specular=0.35)
    floor.data.materials.append(mat)

    # Subtle curved backdrop plane far behind so camera never sees horizon line.
    mesh = bpy.data.meshes.new("BackdropSweep")
    bm = bmesh.new()
    segs = 20
    width = 36.0
    for i in range(segs + 1):
        t = i / segs
        if t < 0.45:
            u = t / 0.45
            y = -4.0 + u * 10.0
            z = -0.002
        else:
            u = (t - 0.45) / 0.55
            ang = u * (math.pi * 0.5)
            y = 6.0 + 3.0 * math.sin(ang)
            z = 3.0 * (1.0 - math.cos(ang)) - 0.002
            if i == segs:
                z = 11.0
        bm.verts.new((-width * 0.5, y, z))
        bm.verts.new((width * 0.5, y, z))
    bm.verts.ensure_lookup_table()
    for i in range(segs):
        v0, v1 = bm.verts[i * 2], bm.verts[i * 2 + 1]
        v2, v3 = bm.verts[(i + 1) * 2 + 1], bm.verts[(i + 1) * 2]
        bm.faces.new((v0, v1, v2, v3))
    bm.normal_update()
    bm.to_mesh(mesh)
    bm.free()
    sweep = bpy.data.objects.new("StudioBackdrop", mesh)
    bpy.context.scene.collection.objects.link(sweep)
    sweep.data.materials.append(
        make_pbr_mat("BackdropMat", (0.94, 0.952, 0.974), metallic=0.0, roughness=0.92, specular=0.1)
    )
    return floor


def build_rounded_box(name: str, sx: float, sy: float, sz: float, bevel_w: float, mat, parent=None, loc=(0, 0, 0)):
    bpy.ops.mesh.primitive_cube_add(size=1.0, location=loc)
    obj = bpy.context.active_object
    obj.name = name
    obj.scale = (sx, sy, sz)
    bpy.ops.object.transform_apply(scale=True)
    bev = obj.modifiers.new("Bevel", "BEVEL")
    bev.width = bevel_w
    bev.segments = 4
    bev.limit_method = "ANGLE"
    bpy.ops.object.modifier_apply(modifier=bev.name)
    for p in obj.data.polygons:
        p.use_smooth = True
    obj.data.materials.append(mat)
    if parent is not None:
        obj.parent = parent
    return obj


def build_screen_quad(name: str, w: float, h: float, mat, parent=None, loc=(0, 0, 0), u0=0.0, u1=1.0, facing="-Y"):
    """Build upright non-mirrored screen quad with exact UV coordinates."""
    mesh = bpy.data.meshes.new(name)
    bm = bmesh.new()
    hw, hh = w * 0.5, h * 0.5
    if facing == "-Y":
        v0 = bm.verts.new((-hw, 0.0, -hh))
        v1 = bm.verts.new((hw, 0.0, -hh))
        v2 = bm.verts.new((hw, 0.0, hh))
        v3 = bm.verts.new((-hw, 0.0, hh))
        uvs = [(u0, 0.0), (u1, 0.0), (u1, 1.0), (u0, 1.0)]
    elif facing == "+Y":
        # Viewer standing at +Y looking toward -Y sees +X on left, -X on right.
        v0 = bm.verts.new((hw, 0.0, -hh))
        v1 = bm.verts.new((-hw, 0.0, -hh))
        v2 = bm.verts.new((-hw, 0.0, hh))
        v3 = bm.verts.new((hw, 0.0, hh))
        uvs = [(u0, 0.0), (u1, 0.0), (u1, 1.0), (u0, 1.0)]
    else:
        raise ValueError(f"unsupported facing: {facing}")
    face = bm.faces.new((v0, v1, v2, v3))
    uv_layer = bm.loops.layers.uv.new("UVMap")
    for loop, uv in zip(face.loops, uvs):
        loop[uv_layer].uv = uv
    bm.normal_update()
    bm.to_mesh(mesh)
    bm.free()

    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    obj.data.materials.append(mat)
    obj.location = loc
    if parent is not None:
        obj.parent = parent
    return obj


def build_iphone(name: str, video_path: Path, loc=(0, 0, 0), rot_deg=(0, 0, 0), scale=1.0):
    root = bpy.data.objects.new(name, None)
    bpy.context.scene.collection.objects.link(root)
    root.location = loc
    root.rotation_euler = Euler(tuple(math.radians(a) for a in rot_deg), "XYZ")
    root.scale = (scale, scale, scale)

    body_mat = make_pbr_mat(f"{name}_Ti", (0.74, 0.75, 0.78), metallic=0.88, roughness=0.22, specular=0.6)
    bezel_mat = make_pbr_mat(f"{name}_Bezel", (0.04, 0.045, 0.055), metallic=0.1, roughness=0.14)
    scr_mat = make_video_screen_mat(f"{name}_ScreenMat", video_path)

    # Dimensions matched to 780x1688 (0.462 ratio)
    sw, sh = 0.69, 1.49
    cw, cd, ch = sw + 0.065, 0.082, sh + 0.070
    build_rounded_box(f"{name}_Chassis", cw, cd, ch, 0.022, body_mat, parent=root, loc=(0, 0, ch * 0.5))
    build_rounded_box(f"{name}_Bezel", cw - 0.024, 0.012, ch - 0.024, 0.014, bezel_mat, parent=root, loc=(0, -cd * 0.5 + 0.002, ch * 0.5))
    build_screen_quad(f"{name}_Screen", sw, sh, scr_mat, parent=root, loc=(0, -cd * 0.5 - 0.005, ch * 0.5), facing="-Y")
    # Small subtle brushed aluminum stand base so phone looks grounded on studio desk
    stand_mat = make_pbr_mat(f"{name}_Stand", (0.82, 0.83, 0.86), metallic=0.85, roughness=0.25)
    build_rounded_box(f"{name}_Dock", 0.56, 0.28, 0.032, 0.01, stand_mat, parent=root, loc=(0, 0.04, 0.016))
    return root


def build_macbook(name: str, video_path: Path, loc=(0, 0, 0), rot_deg=(0, 0, 0), scale=1.0):
    root = bpy.data.objects.new(name, None)
    bpy.context.scene.collection.objects.link(root)
    root.location = loc
    root.rotation_euler = Euler(tuple(math.radians(a) for a in rot_deg), "XYZ")
    root.scale = (scale, scale, scale)

    alu_mat = make_pbr_mat(f"{name}_Alu", (0.81, 0.82, 0.85), metallic=0.90, roughness=0.23, specular=0.6)
    dark_mat = make_pbr_mat(f"{name}_Dark", (0.05, 0.055, 0.065), metallic=0.05, roughness=0.28)
    key_mat = make_pbr_mat(f"{name}_Key", (0.07, 0.075, 0.09), metallic=0.05, roughness=0.35)
    scr_mat = make_video_screen_mat(f"{name}_ScreenMat", video_path)

    bw, bd, bh = 3.16, 2.16, 0.085
    build_rounded_box(f"{name}_Base", bw, bd, bh, 0.022, alu_mat, parent=root, loc=(0, -bd * 0.5 + 0.02, bh * 0.5))
    # Keyboard well & trackpad
    build_rounded_box(f"{name}_KBWell", 2.66, 0.96, 0.012, 0.004, key_mat, parent=root, loc=(0, -0.58, bh + 0.001))
    build_rounded_box(f"{name}_Trackpad", 1.18, 0.72, 0.006, 0.003, make_pbr_mat(f"{name}_TP", (0.76, 0.77, 0.80), metallic=0.65, roughness=0.26), parent=root, loc=(0, -1.52, bh + 0.001))
    # Hinge cylinder
    bpy.ops.mesh.primitive_cylinder_add(vertices=24, radius=0.042, depth=2.36, location=(0, 0.0, bh))
    hinge = bpy.context.active_object
    hinge.name = f"{name}_Hinge"
    hinge.rotation_euler = Euler((0.0, math.pi * 0.5, 0.0), "XYZ")
    hinge.data.materials.append(dark_mat)
    hinge.parent = root

    # Lid tilted 104° open (-14 deg around X so display faces -Y angled slightly upward)
    lid_pivot = bpy.data.objects.new(f"{name}_LidPivot", None)
    bpy.context.scene.collection.objects.link(lid_pivot)
    lid_pivot.parent = root
    lid_pivot.location = (0, 0.0, bh)
    lid_pivot.rotation_euler = Euler((math.radians(-14.0), 0.0, 0.0), "XYZ")

    sw, sh = 2.98, 1.676  # exact 16:9 for 1920x1080
    lw, ld, lh = sw + 0.14, 0.042, sh + 0.14
    build_rounded_box(f"{name}_LidShell", lw, ld, lh, 0.016, alu_mat, parent=lid_pivot, loc=(0, ld * 0.5, lh * 0.5))
    build_rounded_box(f"{name}_LidBezel", lw - 0.03, 0.01, lh - 0.03, 0.01, dark_mat, parent=lid_pivot, loc=(0, -0.002, lh * 0.5))
    build_screen_quad(f"{name}_Screen", sw, sh, scr_mat, parent=lid_pivot, loc=(0, -0.009, lh * 0.5 + 0.008), facing="-Y")
    return root


def build_tablet_slate(name: str, video_path: Path, loc=(0, 0, 0), rot_deg=(0, 0, 0), scale=1.0):
    root = bpy.data.objects.new(name, None)
    bpy.context.scene.collection.objects.link(root)
    root.location = loc
    root.rotation_euler = Euler(tuple(math.radians(a) for a in rot_deg), "XYZ")
    root.scale = (scale, scale, scale)

    alu_mat = make_pbr_mat(f"{name}_Alu", (0.79, 0.80, 0.84), metallic=0.88, roughness=0.24)
    dark_mat = make_pbr_mat(f"{name}_Bezel", (0.045, 0.05, 0.06), metallic=0.1, roughness=0.14)
    scr_mat = make_video_screen_mat(f"{name}_ScreenMat", video_path)

    # 1536x1152 = 4:3
    sw, sh = 1.92, 1.44
    cw, cd, ch = sw + 0.12, 0.064, sh + 0.12
    build_rounded_box(f"{name}_Chassis", cw, cd, ch, 0.02, alu_mat, parent=root, loc=(0, 0, ch * 0.5))
    build_rounded_box(f"{name}_Bezel", cw - 0.024, 0.012, ch - 0.024, 0.014, dark_mat, parent=root, loc=(0, -cd * 0.5 + 0.002, ch * 0.5))
    build_screen_quad(f"{name}_Screen", sw, sh, scr_mat, parent=root, loc=(0, -cd * 0.5 - 0.005, ch * 0.5), facing="-Y")
    return root


def build_iphone_duo(
    name: str,
    folded_video: Path,
    unfolded_video: Path,
    loc=(0, 0, 0),
    rot_deg=(0, 0, 0),
    scale=1.0,
):
    """Build articulated hinged foldable iPhone Duo.

    Returns (root, hinge_mover, left_wing, right_wing, inner_l, inner_r, cover_scr).
    """
    root = bpy.data.objects.new(name, None)
    bpy.context.scene.collection.objects.link(root)
    root.location = loc
    root.rotation_euler = Euler(tuple(math.radians(a) for a in rot_deg), "XYZ")
    root.scale = (scale, scale, scale)

    # Tilt holder tilts device slightly back (-10 deg X) for natural viewing
    tilt = bpy.data.objects.new(f"{name}_Tilt", None)
    bpy.context.scene.collection.objects.link(tilt)
    tilt.parent = root
    tilt.rotation_euler = Euler((math.radians(-10.0), 0.0, 0.0), "XYZ")

    center_slide = bpy.data.objects.new(f"{name}_Center", None)
    bpy.context.scene.collection.objects.link(center_slide)
    center_slide.parent = tilt

    ti_mat = make_pbr_mat(f"{name}_Ti", (0.76, 0.77, 0.81), metallic=0.90, roughness=0.20, specular=0.65)
    hinge_mat = make_pbr_mat(f"{name}_HingeMat", (0.58, 0.60, 0.66), metallic=0.95, roughness=0.16)
    bezel_mat = make_pbr_mat(f"{name}_Bezel", (0.04, 0.045, 0.055), metallic=0.1, roughness=0.12)
    cov_mat = make_video_screen_mat(f"{name}_CoverMat", folded_video)
    inn_mat = make_video_screen_mat(f"{name}_InnerMat", unfolded_video)

    # Unfolded proportions matching 1426x1004 (1.42:1): left half=0.80, right half=0.80, h=1.13
    hw = 0.80
    sh = 1.13
    wing_d = 0.046
    bezel_margin_x = 0.045
    bezel_margin_z = 0.048
    ch = sh + bezel_margin_z * 2.0

    # Vertical hinge spine behind the inner display plane so it never pierces the seam
    bpy.ops.mesh.primitive_cylinder_add(vertices=28, radius=0.018, depth=ch - 0.03, location=(0, 0.016, ch * 0.5))
    spine = bpy.context.active_object
    spine.name = f"{name}_Spine"
    for p in spine.data.polygons:
        p.use_smooth = True
    spine.data.materials.append(hinge_mat)
    spine.parent = center_slide

    # Left wing pivots around X=0. Unfolded: extends [-hw - margin, 0]. Folded: rotates +178 deg around Z -> overlaps [+X] in front (-Y)!
    left_wing = bpy.data.objects.new(f"{name}_LeftWing", None)
    bpy.context.scene.collection.objects.link(left_wing)
    left_wing.parent = center_slide
    lw_w = hw + bezel_margin_x
    build_rounded_box(
        f"{name}_LeftBody",
        lw_w,
        wing_d,
        ch,
        0.014,
        ti_mat,
        parent=left_wing,
        loc=(-lw_w * 0.5 - 0.002, 0.0, ch * 0.5),
    )
    build_rounded_box(
        f"{name}_LeftBezel",
        lw_w - 0.015,
        0.008,
        ch - 0.018,
        0.008,
        bezel_mat,
        parent=left_wing,
        loc=(-lw_w * 0.5 - 0.002, -wing_d * 0.5 + 0.002, ch * 0.5),
    )
    inner_l = build_screen_quad(
        f"{name}_InnerLeft",
        hw,
        sh,
        inn_mat,
        parent=left_wing,
        loc=(-hw * 0.5 - 0.002, -wing_d * 0.5 - 0.005, ch * 0.5),
        u0=0.0,
        u1=0.5,
        facing="-Y",
    )
    # Outer cover screen on LeftWing +Y face (when rotated +178 deg around Z, +Y becomes -Y facing camera!)
    cov_w = hw - 0.02
    cov_h = sh - 0.04
    cover_scr = build_screen_quad(
        f"{name}_CoverScreen",
        cov_w,
        cov_h,
        cov_mat,
        parent=left_wing,
        loc=(-lw_w * 0.5 - 0.002, wing_d * 0.5 + 0.005, ch * 0.5),
        u0=0.0,
        u1=1.0,
        facing="+Y",
    )

    # Right wing pivots around X=0. Unfolded: extends [0, +hw + margin].
    right_wing = bpy.data.objects.new(f"{name}_RightWing", None)
    bpy.context.scene.collection.objects.link(right_wing)
    right_wing.parent = center_slide
    build_rounded_box(
        f"{name}_RightBody",
        lw_w,
        wing_d,
        ch,
        0.014,
        ti_mat,
        parent=right_wing,
        loc=(lw_w * 0.5 + 0.002, 0.0, ch * 0.5),
    )
    build_rounded_box(
        f"{name}_RightBezel",
        lw_w - 0.015,
        0.008,
        ch - 0.018,
        0.008,
        bezel_mat,
        parent=right_wing,
        loc=(lw_w * 0.5 + 0.002, -wing_d * 0.5 + 0.002, ch * 0.5),
    )
    inner_r = build_screen_quad(
        f"{name}_InnerRight",
        hw,
        sh,
        inn_mat,
        parent=right_wing,
        loc=(hw * 0.5 + 0.002, -wing_d * 0.5 - 0.005, ch * 0.5),
        u0=0.5,
        u1=1.0,
        facing="-Y",
    )

    return root, center_slide, left_wing, right_wing, inner_l, inner_r, cover_scr


def setup_camera(loc, target_loc, lens=42.0):
    target = bpy.data.objects.new("CameraTarget", None)
    bpy.context.scene.collection.objects.link(target)
    target.location = target_loc

    cam_data = bpy.data.cameras.new("MainCamera")
    cam_data.lens = lens
    cam_data.clip_start = 0.05
    cam_data.clip_end = 100.0
    cam = bpy.data.objects.new("MainCamera", cam_data)
    bpy.context.scene.collection.objects.link(cam)
    cam.location = loc
    bpy.context.scene.camera = cam

    trk = cam.constraints.new("TRACK_TO")
    trk.target = target
    trk.track_axis = "TRACK_NEGATIVE_Z"
    trk.up_axis = "UP_Y"
    return cam, target


def ease_cubic(t: float) -> float:
    t = max(0.0, min(1.0, t))
    return 4 * t * t * t if t < 0.5 else 1 - pow(-2 * t + 2, 3) / 2


def render_and_encode(scene: bpy.types.Scene, shot_name: str, frame_end: int, out_mp4: Path) -> None:
    fdir = FRAMES_BASE / shot_name
    if fdir.exists():
        shutil.rmtree(fdir)
    fdir.mkdir(parents=True, exist_ok=True)

    scene.frame_start = 1
    scene.frame_end = frame_end
    scene.render.filepath = str(fdir / "frame_")
    bpy.ops.render.render(animation=True)

    subprocess.run(
        [
            "ffmpeg",
            "-y",
            "-loglevel",
            "error",
            "-framerate",
            "30",
            "-i",
            str(fdir / "frame_%04d.png"),
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "15",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            str(out_mp4),
        ],
        check=True,
    )
    print(f"Rendered & encoded {out_mp4} ({frame_end} frames)", flush=True)


def shot_phone_to_mac():
    clear_scene()
    scene = configure_render(fps=30, samples=32)
    setup_studio_world(scene, (0.955, 0.950, 0.940))
    setup_studio_lights()
    add_studio_floor(wood_accent=True)

    build_iphone(
        "HeroiPhone",
        UI_DIR / "ui_mobile_doc.mp4",
        loc=(-1.75, -0.35, 0.0),
        rot_deg=(-10, 0, -14),
        scale=1.0,
    )
    build_macbook(
        "HeroMacBook",
        UI_DIR / "ui_desktop_suite.mp4",
        loc=(1.15, 0.30, 0.0),
        rot_deg=(0, 0, 8),
        scale=1.0,
    )

    cam, target = setup_camera((-2.05, -2.15, 0.98), (-1.75, -0.35, 0.80), lens=44.0)

    nframes = 114  # 3.8s
    for f in range(1, nframes + 1):
        u = ease_cubic((f - 1) / (nframes - 1))
        # Smooth lateral glide from iPhone screen toward MacBook Pro hero angle
        cx = -2.05 + u * (1.28 - (-2.05))
        cy = -2.12 - 0.65 * math.sin(math.pi * u) + u * (-3.15 - (-2.12))
        cz = 0.92 + u * (1.42 - 0.92)
        tx = -1.75 + u * (1.02 - (-1.75))
        ty = -0.35 + u * (0.30 - (-0.35))
        tz = 0.80 + u * (1.02 - 0.80)
        cam.location = (cx, cy, cz)
        target.location = (tx, ty, tz)
        cam.keyframe_insert("location", frame=f)
        target.keyframe_insert("location", frame=f)

    render_and_encode(scene, "phone_to_mac", nframes, OUT_DIR / "b3d_phone_to_mac.mp4")


def shot_duo_unfold():
    clear_scene()
    scene = configure_render(fps=30, samples=16)
    setup_studio_world(scene, (0.88, 0.90, 0.935))
    setup_studio_lights()
    add_studio_floor(desk_color=(0.86, 0.885, 0.92), roughness=0.38)

    _root, center_slide, left_wing, right_wing, inner_l, inner_r, cover_scr = build_iphone_duo(
        "HeroDuo",
        UI_DIR / "ui_duo_folded.mp4",
        UI_DIR / "ui_duo_unfolded.mp4",
        loc=(0.0, 0.0, 0.04),
        rot_deg=(0, 0, 0),
        scale=1.18,
    )
    cam, target = setup_camera((0.0, -3.35, 1.05), (0.0, 0.0, 0.66), lens=40.0)

    nframes = 144  # 4.8s
    for f in range(1, nframes + 1):
        # Frames 1..30: folded cover screen centered; 30..92: smooth 180 deg unfold; 92..144: push in
        if f <= 30:
            open_t = 0.0
        elif f <= 92:
            open_t = ease_cubic((f - 30) / 62.0)
        else:
            open_t = 1.0

        # Folded = 178 deg around Z, unfolded = 0 deg
        angle_l = math.radians(178.0 * (1.0 - open_t))
        left_wing.rotation_euler = (0.0, 0.0, angle_l)
        left_wing.location = (0.0, -0.050 * (1.0 - open_t), 0.0)
        right_wing.rotation_euler = (0.0, 0.0, 0.0)

        # Keep device horizontally centered as left wing swings from [+X] (folded) to [-X] (unfolded)
        center_slide.location = (-0.422 * (1.0 - open_t), 0.0, 0.0)

        # Avoid any inner/cover face clash at extreme fold
        hide_inner = open_t < 0.06
        inner_l.hide_render = hide_inner
        inner_r.hide_render = hide_inner
        cover_scr.hide_render = open_t > 0.45

        left_wing.keyframe_insert("rotation_euler", frame=f)
        left_wing.keyframe_insert("location", frame=f)
        center_slide.keyframe_insert("location", frame=f)
        inner_l.keyframe_insert("hide_render", frame=f)
        inner_r.keyframe_insert("hide_render", frame=f)
        cover_scr.keyframe_insert("hide_render", frame=f)

        orbit_x = -0.35 * math.sin(math.pi * open_t)
        cy = -3.35 - 0.35 * math.sin(math.pi * open_t) + 0.30 * ease_cubic(max(0.0, (f - 92) / 52.0))
        cz = 1.05 + 0.14 * math.sin(math.pi * open_t)
        cam.location = (orbit_x, cy, cz)
        target.location = (0.0, 0.0, 0.66)
        cam.keyframe_insert("location", frame=f)
        target.keyframe_insert("location", frame=f)

    render_and_encode(scene, "duo_unfold", nframes, OUT_DIR / "b3d_duo_unfold.mp4")


def shot_all_platforms_finale():
    clear_scene()
    scene = configure_render(fps=30, samples=16)
    setup_studio_world(scene, (0.89, 0.91, 0.94))
    setup_studio_lights()
    add_studio_floor(desk_color=(0.87, 0.895, 0.93), roughness=0.40)

    # Subtle architectural brand-blue sync arc inlay flush on plinth
    bpy.ops.mesh.primitive_torus_add(
        major_radius=2.35,
        minor_radius=0.012,
        major_segments=96,
        minor_segments=12,
        location=(0.0, 0.2, 0.002),
    )
    ring = bpy.context.active_object
    ring.name = "SyncArcInlay"
    ring_mat = bpy.data.materials.new("BrandBlueSync")
    ring_mat.use_nodes = True
    bsdf = ring_mat.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = (0.078, 0.337, 0.941, 1.0)
    if "Emission Color" in bsdf.inputs:
        bsdf.inputs["Emission Color"].default_value = (0.078, 0.337, 0.941, 1.0)
        bsdf.inputs["Emission Strength"].default_value = 0.85
    ring.data.materials.append(ring_mat)

    # Center-left MacBook Pro running AI RAG dialog
    build_macbook(
        "FinMacBook",
        UI_DIR / "ui_desktop_ai.mp4",
        loc=(-1.05, 0.48, 0.0),
        rot_deg=(0, 0, 14),
        scale=0.92,
    )
    # Center-right Unfolded iPhone Duo running Slides / Whiteboard
    _r, c_s, lw, rw, il, ir, cov = build_iphone_duo(
        "FinDuo",
        UI_DIR / "ui_duo_folded.mp4",
        UI_DIR / "ui_duo_unfolded.mp4",
        loc=(1.78, 0.15, 0.02),
        rot_deg=(0, 0, -18),
        scale=0.98,
    )
    cov.hide_render = True
    # Front-left Standard iPhone running Mobile Doc
    build_iphone(
        "FinPhone",
        UI_DIR / "ui_mobile_doc.mp4",
        loc=(-2.35, -0.35, 0.0),
        rot_deg=(-12, 0, 22),
        scale=0.88,
    )
    # Front-right Web / Tablet Slate running Wiki / Drive
    build_tablet_slate(
        "FinWebSlate",
        UI_DIR / "ui_web_tablet.mp4",
        loc=(3.05, -0.10, 0.0),
        rot_deg=(-10, 0, -28),
        scale=0.82,
    )

    cam, target = setup_camera((1.05, -4.75, 1.62), (0.45, 0.12, 0.85), lens=35.0)

    nframes = 150  # 5.0s
    for f in range(1, nframes + 1):
        u = ease_cubic((f - 1) / (nframes - 1))
        cx = 1.05 + u * (0.18 - 1.05)
        cy = -4.75 + u * (-6.45 - (-4.75))
        cz = 1.62 + u * (2.05 - 1.62)
        tx = 0.45 + u * (0.18 - 0.45)
        ty = 0.12
        tz = 0.85 + u * (0.90 - 0.85)
        cam.location = (cx, cy, cz)
        target.location = (tx, ty, tz)
        cam.keyframe_insert("location", frame=f)
        target.keyframe_insert("location", frame=f)

    render_and_encode(scene, "all_platforms_finale", nframes, OUT_DIR / "b3d_all_platforms_finale.mp4")


def main() -> None:
    which = os.environ.get("BLENDER_SHOT", "all").strip().lower()
    if which in ("all", "phone_to_mac"):
        shot_phone_to_mac()
    if which in ("all", "duo_unfold"):
        shot_duo_unfold()
    if which in ("all", "all_platforms"):
        shot_all_platforms_finale()


if __name__ == "__main__":
    main()
