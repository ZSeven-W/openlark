#!/usr/bin/env python3
"""Assemble final 1920x1080 30fps Jiange cross-platform promo MP4 with H3 BGM + SFX + typography."""

import json
import math
import os
import struct
import subprocess
import wave
from pathlib import Path

ROOT = Path("/Users/kayshen/Workspace/ZSeven-W/jiange/promo")
H3_DIR = ROOT / "h3"
UI_DIR = ROOT / "ui_captures"
B3D_DIR = ROOT / "blender"
SEG_DIR = ROOT / "segments"
PREVIEW_DIR = ROOT / "preview"
SEG_DIR.mkdir(parents=True, exist_ok=True)
PREVIEW_DIR.mkdir(parents=True, exist_ok=True)

FONT = "/System/Library/Fonts/Hiragino Sans GB.ttc"
FPS = 30
W, H = 1920, 1080
XFADE = 0.35

# Trim metadata can be tuned via environment or promo/h3/trim_config.json after inspecting H3 frames.
TRIM_CFG_PATH = H3_DIR / "trim_config.json"


def run(cmd: list[str]) -> None:
    subprocess.run(cmd, check=True)


def probe_duration(path: Path) -> float:
    out = subprocess.check_output(
        [
            "ffprobe",
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=nw=1:nk=1",
            str(path),
        ],
        text=True,
    ).strip()
    return float(out)


def esc(txt: str) -> str:
    return (
        txt.replace("\\", "\\\\")
        .replace(":", "\\:")
        .replace("'", "\\'")
        .replace("%", "\\%")
        .replace(",", "\\,")
    )


def load_trims() -> dict:
    if TRIM_CFG_PATH.exists():
        return json.loads(TRIM_CFG_PATH.read_text(encoding="utf-8"))
    return {
        "h3_s1_commute": 0.4,
        "h3_s2_office": 0.4,
        "h3_s3_meeting": 0.4,
        "h3_s4_cafe": 0.5,
    }


def make_human_segment(
    src: Path,
    dst: Path,
    start_s: float,
    dur_s: float,
    time_label: str,
    headline: str,
    subline: str,
) -> float:
    src_dur = probe_duration(src)
    safe_start = min(max(0.0, start_s), max(0.0, src_dur - dur_s - 0.1))
    n_frames = int(round(dur_s * FPS))
    exact_dur = n_frames / FPS
    t_end = exact_dur - 0.15

    # Subtle 1.0 -> 1.05 push-in + warm clean grading + crisp gradient legibility scrim at bottom-left
    vf = (
        f"trim=start={safe_start:.3f}:duration={exact_dur + 0.25:.3f},setpts=PTS-STARTPTS,"
        f"fps={FPS},"
        f"scale=2040:1148:force_original_aspect_ratio=increase:flags=lanczos,"
        f"crop=1920:1080,"
        f"zoompan=z='1.0+0.045*(on/{n_frames})':x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':d=1:s={W}x{H}:fps={FPS},"
        f"eq=contrast=1.03:saturation=1.06:brightness=0.01,"
        f"drawbox=x=0:y={H - 250}:w={W}:h=250:color=black@0.32:t=fill,"
        f"drawtext=fontfile='{FONT}':text='{esc(time_label)}':fontsize=26:fontcolor=0x93C5FD:"
        f"x=108:y={H - 208}:alpha='if(lt(t,0.3),t/0.3,if(gt(t,{t_end:.2f}),max(0,({exact_dur:.2f}-t)/0.15),1))',"
        f"drawtext=fontfile='{FONT}':text='{esc(headline)}':fontsize=54:fontcolor=white:"
        f"shadowcolor=black@0.45:shadowx=0:shadowy=3:"
        f"x=108:y={H - 162}:alpha='if(lt(t,0.35),t/0.35,if(gt(t,{t_end:.2f}),max(0,({exact_dur:.2f}-t)/0.15),1))',"
        f"drawtext=fontfile='{FONT}':text='{esc(subline)}':fontsize=28:fontcolor=0xE2E8F0:"
        f"x=108:y={H - 96}:alpha='if(lt(t,0.45),t/0.45,if(gt(t,{t_end:.2f}),max(0,({exact_dur:.2f}-t)/0.15),1))',"
        f"trim=duration={exact_dur:.4f},setsar=1,format=yuv420p"
    )
    run(
        [
            "ffmpeg",
            "-y",
            "-loglevel",
            "error",
            "-i",
            str(src),
            "-vf",
            vf,
            "-r",
            str(FPS),
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "15",
            str(dst),
        ]
    )
    return exact_dur


def make_blender_segment(
    src: Path,
    dst: Path,
    dur_s: float,
    kicker: str,
    headline: str,
    pos: str = "top_left",
) -> float:
    n_frames = int(round(dur_s * FPS))
    exact_dur = n_frames / FPS
    t_end = exact_dur - 0.15
    if pos == "bottom_pill":
        pill_txt = f"{kicker} · {headline}"
        vf = (
            f"fps={FPS},scale={W}:{H}:flags=lanczos,"
            f"drawbox=x=460:y={H - 86}:w=1000:h=52:color=0x0F172A@0.86:t=fill,"
            f"drawtext=fontfile='{FONT}':text='{esc(pill_txt)}':"
            f"fontsize=26:fontcolor=white:x=(w-text_w)/2:y={H - 72}:"
            f"alpha='if(lt(t,0.3),t/0.3,if(gt(t,{t_end:.2f}),max(0,({exact_dur:.2f}-t)/0.15),1))',"
            f"trim=duration={exact_dur:.4f},setsar=1,format=yuv420p"
        )
    else:
        y_k = 64
        y_h = 100
        vf = (
            f"fps={FPS},scale={W}:{H}:flags=lanczos,"
            f"drawtext=fontfile='{FONT}':text='{esc(kicker)}':fontsize=24:fontcolor=0x1456F0:"
            f"x=88:y={y_k}:alpha='if(lt(t,0.35),t/0.35,if(gt(t,{t_end:.2f}),max(0,({exact_dur:.2f}-t)/0.15),1))',"
            f"drawtext=fontfile='{FONT}':text='{esc(headline)}':fontsize=42:fontcolor=0x0F172A:"
            f"shadowcolor=white@0.85:shadowx=0:shadowy=2:"
            f"x=88:y={y_h}:alpha='if(lt(t,0.4),t/0.4,if(gt(t,{t_end:.2f}),max(0,({exact_dur:.2f}-t)/0.15),1))',"
            f"trim=duration={exact_dur:.4f},setsar=1,format=yuv420p"
        )
    run(
        [
            "ffmpeg",
            "-y",
            "-loglevel",
            "error",
            "-i",
            str(src),
            "-vf",
            vf,
            "-r",
            str(FPS),
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "15",
            str(dst),
        ]
    )
    return exact_dur


def make_desktop_ui_segment(src: Path, dst: Path, dur_s: float = 7.4) -> float:
    n_frames = int(round(dur_s * FPS))
    exact_dur = n_frames / FPS
    # Desktop Suite: Doc (0..2.3s), Sheet (2.3..4.8s), Base (4.8..7.4s)
    # Add clean floating bottom editorial pill without obscuring workspace controls.
    vf = (
        f"fps={FPS},scale={W}:{H}:flags=lanczos,"
        f"drawbox=x=520:y={H - 86}:w=880:h=52:color=0x0F172A@0.84:t=fill,"
        f"drawtext=fontfile='{FONT}':text='云文档 · 实时块编辑与全端同步':"
        f"fontsize=26:fontcolor=white:x=(w-text_w)/2:y={H - 72}:"
        f"enable='between(t,0.15,2.25)',"
        f"drawtext=fontfile='{FONT}':text='电子表格 · 原生公式引擎实时重算':"
        f"fontsize=26:fontcolor=white:x=(w-text_w)/2:y={H - 72}:"
        f"enable='between(t,2.30,4.75)',"
        f"drawtext=fontfile='{FONT}':text='多维表格 · 网格 / 看板 / 仪表盘一键切换':"
        f"fontsize=26:fontcolor=white:x=(w-text_w)/2:y={H - 72}:"
        f"enable='between(t,4.80,{exact_dur:.2f})',"
        f"trim=duration={exact_dur:.4f},setsar=1,format=yuv420p"
    )
    run(
        [
            "ffmpeg",
            "-y",
            "-loglevel",
            "error",
            "-i",
            str(src),
            "-vf",
            vf,
            "-r",
            str(FPS),
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "14",
            str(dst),
        ]
    )
    return exact_dur


def make_endcard_segment(lockup_png: Path, dst: Path, dur_s: float = 3.6) -> float:
    n_frames = int(round(dur_s * FPS))
    exact_dur = n_frames / FPS
    fc = (
        f"[0:v]scale=480:-1,format=rgba,"
        f"fade=t=in:st=0.05:d=0.45:alpha=1[logo];"
        f"color=c=0xFFFFFF:s={W}x{H}:r={FPS}:d={exact_dur:.4f}[bg];"
        f"[bg][logo]overlay=x=(W-w)/2:y='(H-h)*0.34 - 18*sin(min(t/0.55,1)*PI/2)':shortest=1,"
        f"drawbox=x=760:y=560:w=400:h=3:color=0x1456F0@0.9:t=fill:enable='gte(t,0.35)',"
        f"drawtext=fontfile='{FONT}':text='笺格 Jiange · 一套纯 Rust 代码，全端原生协同':"
        f"fontsize=42:fontcolor=0x0F172A:x=(w-text_w)/2:y=600:"
        f"alpha='if(lt(t,0.35),0,if(lt(t,0.75),(t-0.35)/0.4,1))',"
        f"drawtext=fontfile='{FONT}':text='macOS  ·  Windows  ·  Linux  ·  iOS  ·  iPhone Duo  ·  Android  ·  WebGPU':"
        f"fontsize=26:fontcolor=0x475569:x=(w-text_w)/2:y=674:"
        f"alpha='if(lt(t,0.55),0,if(lt(t,0.95),(t-0.55)/0.4,1))',"
        f"drawbox=x=785:y=752:w=350:h=54:color=0x1456F0:t=fill:enable='gte(t,0.75)',"
        f"drawtext=fontfile='{FONT}':text='从桌面到口袋，现在开始':"
        f"fontsize=24:fontcolor=white:x=(w-text_w)/2:y=767:"
        f"alpha='if(lt(t,0.75),0,if(lt(t,1.10),(t-0.75)/0.35,1))',"
        f"format=yuv420p[v]"
    )
    run(
        [
            "ffmpeg",
            "-y",
            "-loglevel",
            "error",
            "-loop",
            "1",
            "-t",
            f"{exact_dur:.4f}",
            "-i",
            str(lockup_png),
            "-filter_complex",
            fc,
            "-map",
            "[v]",
            "-r",
            str(FPS),
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "14",
            str(dst),
        ]
    )
    return exact_dur


def synth_sfx_wav(path: Path, total_s: float) -> None:
    sr = 48000
    n_samples = int(round(total_s * sr))
    buf = [0.0] * n_samples

    def add_tap(t0: float, freq: float = 950.0, amp: float = 0.09, dur: float = 0.035):
        s0 = int(t0 * sr)
        cnt = int(dur * sr)
        for i in range(cnt):
            idx = s0 + i
            if 0 <= idx < n_samples:
                t = i / sr
                env = math.exp(-t * 95.0)
                buf[idx] += amp * env * (0.65 * math.sin(2 * math.pi * freq * t) + 0.35 * math.sin(2 * math.pi * freq * 1.9 * t))

    def add_chime(t0: float, freqs: list[float], amp: float = 0.14):
        for k, f in enumerate(freqs):
            s0 = int((t0 + k * 0.055) * sr)
            cnt = int(0.85 * sr)
            for i in range(cnt):
                idx = s0 + i
                if 0 <= idx < n_samples:
                    t = i / sr
                    env = (1.0 - math.exp(-t * 90.0)) * math.exp(-t * 4.2)
                    buf[idx] += amp * env * math.sin(2 * math.pi * f * t)

    def add_swoosh(t0: float, dur: float = 0.55, amp: float = 0.11):
        s0 = int(t0 * sr)
        cnt = int(dur * sr)
        for i in range(cnt):
            idx = s0 + i
            if 0 <= idx < n_samples:
                u = i / cnt
                env = math.sin(math.pi * u) ** 1.6
                f = 180.0 + 360.0 * u
                buf[idx] += amp * env * math.sin(2 * math.pi * f * (i / sr))

    # Subtle keyboard cadence on desktop beat
    for k in range(8):
        add_tap(10.8 + k * 0.21, freq=880.0 + (k % 3) * 110.0, amp=0.07)
    # Hinge unfold sweep
    add_swoosh(20.8, dur=0.70, amp=0.10)
    # Multi-platform sync chime & end card chime
    add_chime(25.1, [523.25, 659.25, 783.99], amp=0.09)
    add_chime(total_s - 3.3, [523.25, 659.25, 783.99, 1046.50], amp=0.11)

    with wave.open(str(path), "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(sr)
        frames = bytearray()
        for v in buf:
            clamped = max(-0.95, min(0.95, v))
            iv = int(clamped * 32767)
            frames.extend(struct.pack("<hh", iv, iv))
        wf.writeframes(bytes(frames))


def main() -> None:
    trims = load_trims()
    segs: list[tuple[Path, float]] = []

    d1 = make_human_segment(
        H3_DIR / "h3_s1_commute.mp4",
        SEG_DIR / "01_commute.mp4",
        trims.get("h3_s1_commute", 0.4),
        3.6,
        "08:42 · 通勤路上",
        "灵感，不必等回到工位",
        "手机端即刻批注 · 毫秒级实时同步",
    )
    segs.append((SEG_DIR / "01_commute.mp4", d1))

    d2 = make_blender_segment(
        B3D_DIR / "b3d_phone_to_mac.mp4",
        SEG_DIR / "02_phone_to_mac.mp4",
        3.8,
        "全端毫秒同步",
        "随手批注，丝滑延续至桌面端",
        pos="bottom_pill",
    )
    segs.append((SEG_DIR / "02_phone_to_mac.mp4", d2))

    d3 = make_human_segment(
        H3_DIR / "h3_s2_office.mp4",
        SEG_DIR / "03_office.mp4",
        trims.get("h3_s2_office", 0.4),
        3.2,
        "09:30 · 回到工位",
        "同一份文档，桌面全速展开",
        "macOS · Windows · Linux 原生 GPU 渲染",
    )
    segs.append((SEG_DIR / "03_office.mp4", d3))

    d4 = make_desktop_ui_segment(
        UI_DIR / "ui_desktop_suite.mp4",
        SEG_DIR / "04_desktop_suite.mp4",
        7.4,
    )
    segs.append((SEG_DIR / "04_desktop_suite.mp4", d4))

    d5 = make_human_segment(
        H3_DIR / "h3_s3_meeting.mp4",
        SEG_DIR / "05_meeting.mp4",
        trims.get("h3_s3_meeting", 0.4),
        3.0,
        "14:15 · 会议室协作",
        "一展成屏，团队当场共创",
        "幻灯片与画板 · 原生大屏体验",
    )
    segs.append((SEG_DIR / "05_meeting.mp4", d5))

    d6 = make_blender_segment(
        B3D_DIR / "b3d_duo_unfold.mp4",
        SEG_DIR / "06_duo_unfold.mp4",
        4.8,
        "折叠屏自适应",
        "iPhone Duo 外屏到展开大屏无感切换",
        pos="bottom_pill",
    )
    segs.append((SEG_DIR / "06_duo_unfold.mp4", d6))

    d7 = make_blender_segment(
        B3D_DIR / "b3d_all_platforms_finale.mp4",
        SEG_DIR / "07_all_platforms.mp4",
        5.0,
        "纯 RUST 全端内核",
        "一套代码，全平台原生 GPU 渲染与本地 RAG 问答",
        pos="top_left",
    )
    segs.append((SEG_DIR / "07_all_platforms.mp4", d7))

    d8 = make_human_segment(
        H3_DIR / "h3_s4_cafe.mp4",
        SEG_DIR / "08_cafe.mp4",
        trims.get("h3_s4_cafe", 0.5),
        2.5,
        "17:20 · 咖啡小憩",
        "从桌面到口袋，工作本该如此轻盈",
        "离线可用 · 随地续写",
    )
    segs.append((SEG_DIR / "08_cafe.mp4", d8))

    d9 = make_endcard_segment(
        UI_DIR / "jiange-lockup.png",
        SEG_DIR / "09_endcard.mp4",
        3.6,
    )
    segs.append((SEG_DIR / "09_endcard.mp4", d9))

    # Build xfade chain
    cmd = ["ffmpeg", "-y", "-loglevel", "error"]
    for p, _ in segs:
        cmd.extend(["-i", str(p)])

    # Total duration with XFADE transitions between each pair
    total_dur = sum(d for _, d in segs) - XFADE * (len(segs) - 1)
    sfx_wav = ROOT / "scripts" / "synth_sfx.wav"
    synth_sfx_wav(sfx_wav, total_dur)
    bgm_mp3 = H3_DIR / "h3_bgm.mp3"

    cmd.extend(["-i", str(bgm_mp3), "-i", str(sfx_wav)])

    fc_parts = []
    cur_label = "[0:v]"
    cum = segs[0][1]
    for i in range(1, len(segs)):
        offset = cum - XFADE
        nxt_label = f"[v{i}]" if i < len(segs) - 1 else "[vout]"
        trans = "dissolve" if i == len(segs) - 1 else "fade"
        fc_parts.append(
            f"{cur_label}[{i}:v]xfade=transition={trans}:duration={XFADE:.2f}:offset={offset:.4f}{nxt_label}"
        )
        cur_label = nxt_label
        cum = offset + segs[i][1]

    bgm_idx = len(segs)
    sfx_idx = len(segs) + 1
    fade_out_st = max(1.0, total_dur - 2.3)
    fc_parts.append(
        f"[{bgm_idx}:a]atrim=0:{total_dur:.4f},asetpts=PTS-STARTPTS,"
        f"afade=t=in:st=0:d=0.45,afade=t=out:st={fade_out_st:.3f}:d=2.30,volume=0.92[bgm]"
    )
    fc_parts.append(
        f"[{sfx_idx}:a]atrim=0:{total_dur:.4f},asetpts=PTS-STARTPTS,volume=0.35[sfx]"
    )
    fc_parts.append("[bgm][sfx]amix=inputs=2:duration=first:normalize=0,loudnorm=I=-15:TP=-1.5:LRA=9[aout]")

    out_master = ROOT / "jiange_cross_platform_promo_1080p.mp4"
    cmd.extend(
        [
            "-filter_complex",
            ";".join(fc_parts),
            "-map",
            "[vout]",
            "-map",
            "[aout]",
            "-r",
            str(FPS),
            "-c:v",
            "libx264",
            "-profile:v",
            "high",
            "-level:v",
            "4.1",
            "-preset",
            "slow",
            "-crf",
            "17",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-ar",
            "48000",
            "-movflags",
            "+faststart",
            str(out_master),
        ]
    )
    run(cmd)
    final_dur = probe_duration(out_master)
    print(f"Master rendered: {out_master} ({final_dur:.2f}s)", flush=True)

    # Generate 12-frame review contact sheet + 3 full-res preview stills
    sheet = PREVIEW_DIR / "final_review_sheet.png"
    run(
        [
            "ffmpeg",
            "-y",
            "-loglevel",
            "error",
            "-i",
            str(out_master),
            "-vf",
            f"fps=12/{final_dur:.3f},scale=640:360,tile=4x3",
            "-frames:v",
            "1",
            str(sheet),
        ]
    )
    for idx, t in enumerate([1.5, 13.0, 23.0, 27.5, final_dur - 1.2], start=1):
        run(
            [
                "ffmpeg",
                "-y",
                "-loglevel",
                "error",
                "-ss",
                f"{max(0.0, t):.2f}",
                "-i",
                str(out_master),
                "-frames:v",
                "1",
                str(PREVIEW_DIR / f"master_key_{idx}.png"),
            ]
        )
    print(f"Review contact sheet & key frames saved in {PREVIEW_DIR}", flush=True)


if __name__ == "__main__":
    main()
