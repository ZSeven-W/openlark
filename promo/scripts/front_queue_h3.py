#!/usr/bin/env python3
"""Submit our 5 H3 jobs via /h3ai/*, promote them to the front of ComfyUI queue, and download."""

import concurrent.futures
import json
import os
import subprocess
import sys
import time
import urllib.parse
import urllib.request
from pathlib import Path

BASE = "https://u1306793-rmbt1nsjksqzhptl4e440ojgczhp5tqf-79568b3eabd9.westb.seetacloud.com:8443"
OUT_DIR = Path("/Users/kayshen/Workspace/ZSeven-W/jiange/promo/h3")
OUT_DIR.mkdir(parents=True, exist_ok=True)

JOBS = [
    {
        "name": "s1_commute",
        "endpoint": "/h3ai/video",
        "out": OUT_DIR / "h3_s1_commute.mp4",
        "payload": {
            "prompt": (
                "Cinematic live-action film shot, 24fps, 35mm lens, shallow depth of field. "
                "A young Chinese product designer in a minimalist light beige jacket standing near "
                "a bright morning subway train window, warm golden sunlight illuminating their face, "
                "calmly reading and tapping a sleek modern smartphone with one thumb, subtle focused "
                "smile, clean urban morning bokeh outside window, natural skin tones, Apple commercial "
                "cinematography, realistic motion."
            ),
            "seconds": 5,
            "width": 864,
            "height": 480,
            "steps": 8,
            "wait": False,
        },
    },
    {
        "name": "s2_office",
        "endpoint": "/h3ai/video",
        "out": OUT_DIR / "h3_s2_office.mp4",
        "payload": {
            "prompt": (
                "Cinematic live-action film shot, 24fps, 35mm lens, soft natural daylight. "
                "A young Chinese tech creator seated at a bright minimalist light-oak desk in a "
                "sunlit modern design studio, typing fluidly on a sleek silver aluminum laptop with "
                "a relaxed confident smile, gentle camera push-in, clean architectural glass "
                "background, warm natural color grading, Apple commercial style."
            ),
            "seconds": 5,
            "width": 864,
            "height": 480,
            "steps": 8,
            "wait": False,
        },
    },
    {
        "name": "s3_meeting",
        "endpoint": "/h3ai/video",
        "out": OUT_DIR / "h3_s3_meeting.mp4",
        "payload": {
            "prompt": (
                "Cinematic live-action film shot, 24fps, 35mm lens, bright natural daylight. "
                "Two young Chinese teammates in a clean modern glass-walled conference room leaning "
                "in over a sleek unfolded foldable tablet-phone on a pale wood conference table, one "
                "pointing enthusiastically at the screen while the other nods and smiles in "
                "agreement, authentic human teamwork, soft depth of field, warm minimalist aesthetic."
            ),
            "seconds": 5,
            "width": 864,
            "height": 480,
            "steps": 8,
            "wait": False,
        },
    },
    {
        "name": "s4_cafe",
        "endpoint": "/h3ai/video",
        "out": OUT_DIR / "h3_s4_cafe.mp4",
        "payload": {
            "prompt": (
                "Cinematic live-action film shot, 24fps, 50mm lens, warm late-afternoon golden "
                "hour light. A young Chinese creative relaxing at a sunlit minimalist cafe table "
                "beside a sleek silver laptop and smartphone, taking a calm sip of coffee and "
                "glancing at the phone with a genuine satisfied smile, soft warm rim light, shallow "
                "depth of field, commercial lifestyle cinematography."
            ),
            "seconds": 5,
            "width": 864,
            "height": 480,
            "steps": 8,
            "wait": False,
        },
    },
    {
        "name": "h3_bgm",
        "endpoint": "/h3ai/music",
        "out": OUT_DIR / "h3_bgm.mp3",
        "payload": {
            "caption": (
                "### Global Metadata\n"
                "38s warm modern minimalist instrumental tech commercial soundtrack, 112 BPM, "
                "clean felt acoustic piano, soft warm synth plucks, subtle uplifting lo-fi pop "
                "percussion groove, crisp bright modern daylight mood, starts intimate and gentle, "
                "builds into energetic smooth collaborative rhythm, resolves cleanly on a warm major "
                "chord, no vocals, instrumental only"
            ),
            "lyrics": "[inst]\n",
            "seconds": 38,
            "wait": False,
        },
    },
]


def log(msg: str) -> None:
    print(f"[{time.strftime('%H:%M:%S')}] {msg}", flush=True)


def http_json(method: str, url: str, payload: dict | None = None, timeout: int = 60) -> dict:
    data = None if payload is None else json.dumps(payload).encode("utf-8")
    headers = {"Content-Type": "application/json"} if payload is not None else {}
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        raw = resp.read().decode("utf-8", errors="replace").strip()
        return json.loads(raw) if raw else {}


def view_url(item: dict) -> str:
    q = urllib.parse.urlencode(
        {
            "filename": item["filename"],
            "subfolder": item.get("subfolder", ""),
            "type": item.get("type", "output"),
        }
    )
    return f"/view?{q}"


def extract_media_url(data: dict) -> str | None:
    if isinstance(data.get("url"), str) and data["url"]:
        return data["url"]
    if isinstance(data.get("urls"), list) and data["urls"]:
        return data["urls"][0]
    for key in ("files", "outputs", "result"):
        val = data.get(key)
        if isinstance(val, dict):
            if isinstance(val.get("url"), str) and val["url"]:
                return val["url"]
            if "filename" in val:
                return view_url(val)
            for node_out in val.values():
                if isinstance(node_out, dict):
                    for media_key in ("videos", "gifs", "audio", "audios", "files", "images"):
                        arr = node_out.get(media_key)
                        if isinstance(arr, list) and arr:
                            item = arr[0]
                            if isinstance(item, dict):
                                if isinstance(item.get("url"), str) and item["url"]:
                                    return item["url"]
                                if "filename" in item:
                                    return view_url(item)
        elif isinstance(val, list) and val:
            first = val[0]
            if isinstance(first, str) and first:
                return first
            if isinstance(first, dict):
                if isinstance(first.get("url"), str) and first["url"]:
                    return first["url"]
                if "filename" in first:
                    return view_url(first)
    return None


def download_file(url: str, dst: Path) -> None:
    full_url = url if url.startswith("http") else f"{BASE.rstrip('/')}/{url.lstrip('/')}"
    tmp = dst.with_suffix(dst.suffix + ".part")
    req = urllib.request.Request(full_url, method="GET")
    with urllib.request.urlopen(req, timeout=300) as resp, open(tmp, "wb") as f:
        while True:
            chunk = resp.read(65536)
            if not chunk:
                break
            f.write(chunk)
    os.replace(tmp, dst)


def submit_and_promote_all() -> list[tuple[str, str, Path]]:
    submitted: list[tuple[str, str, Path]] = []
    for job in JOBS:
        out: Path = job["out"]
        if out.exists() and out.stat().st_size > 51200:
            log(f"{job['name']}: already cached ({out.stat().st_size} bytes)")
            continue
        res = http_json("POST", f"{BASE}{job['endpoint']}", job["payload"], timeout=60)
        pid = res.get("id") or res.get("prompt_id") or res.get("task_id")
        if not pid:
            raise RuntimeError(f"submit {job['name']} failed: {res}")
        log(f"{job['name']}: submitted initial id={pid}")
        submitted.append((job["name"], pid, out))

    if not submitted:
        return []

    q = http_json("GET", f"{BASE}/queue")
    run_ids = {item[1] for item in q.get("queue_running", [])}
    pending_by_id = {item[1]: item[2] for item in q.get("queue_pending", [])}

    to_delete = [pid for _, pid, _ in submitted if pid in pending_by_id]
    to_resubmit = [(n, pending_by_id[pid], out) for n, pid, out in submitted if pid in pending_by_id]
    active: list[tuple[str, str, Path]] = [(n, pid, out) for n, pid, out in submitted if pid not in pending_by_id]

    if to_delete:
        log(f"Moving {len(to_delete)} jobs to FRONT of queue...")
        http_json("POST", f"{BASE}/queue", {"delete": to_delete})
        for n, wf, out in reversed(to_resubmit):
            res = http_json("POST", f"{BASE}/prompt", {"prompt": wf, "front": True})
            new_id = res.get("prompt_id")
            if not new_id:
                raise RuntimeError(f"POST /prompt front=true failed for {n}: {res}")
            log(f"{n}: jumped to FRONT -> prompt_id={new_id}")
            active.append((n, new_id, out))

    q_after = http_json("GET", f"{BASE}/queue")
    tracked = {pid: n for n, pid, _ in active}
    log(
        f"Queue after front-jump: running={[r[1] for r in q_after.get('queue_running', [])]}, "
        f"pending={len(q_after.get('queue_pending', []))}"
    )
    for idx, item in enumerate(q_after.get("queue_pending", [])):
        if item[1] in tracked:
            log(f"  pos {idx+1}: {tracked[item[1]]} ({item[1]})")

    return active


def poll_and_download(name: str, pid: str, out: Path) -> dict:
    if out.exists() and out.stat().st_size > 51200:
        return {"name": name, "path": str(out), "size": out.stat().st_size}

    deadline = time.monotonic() + 1800
    last_state = None
    while time.monotonic() < deadline:
        media_url = None
        state = ""
        st = {}
        try:
            st = http_json("GET", f"{BASE}/h3ai/status/{pid}", timeout=45)
            state = str(st.get("state", st.get("status", ""))).lower()
            media_url = extract_media_url(st)
        except Exception as exc:
            log(f"{name}: status err: {exc}")

        if not media_url and state in ("done", "completed", "success", "finished", ""):
            try:
                hist = http_json("GET", f"{BASE}/history/{pid}", timeout=45)
                if pid in hist and isinstance(hist[pid], dict):
                    media_url = extract_media_url(hist[pid])
                    st_info = hist[pid].get("status", {})
                    if str(st_info.get("status_str", "")).lower() == "error":
                        raise RuntimeError(f"{name} ({pid}) ComfyUI error: {st_info}")
            except RuntimeError:
                raise
            except Exception:
                pass

        if state and state != last_state:
            log(f"{name}: state -> {state}")
            last_state = state

        if state in ("failed", "error"):
            raise RuntimeError(f"{name} ({pid}) failed: {json.dumps(st, ensure_ascii=False)}")

        if media_url:
            log(f"{name}: downloading {media_url}")
            download_file(media_url, out)
            sz = out.stat().st_size
            if sz <= 51200:
                raise RuntimeError(f"{name} downloaded only {sz} bytes")
            log(f"{name}: DONE ({sz} bytes) -> {out}")
            return {"name": name, "path": str(out), "size": sz}

        if state in ("done", "completed", "success", "finished"):
            raise RuntimeError(f"{name} finished with no url: {json.dumps(st, ensure_ascii=False)}")

        time.sleep(6)

    raise TimeoutError(f"{name} ({pid}) timed out")


def probe_duration(path: Path) -> str:
    try:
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
        return f"{float(out):.2f}s"
    except Exception as exc:
        return f"err:{exc}"


def main() -> int:
    active = submit_and_promote_all()
    results = []
    errors = []
    if active:
        with concurrent.futures.ThreadPoolExecutor(max_workers=len(active)) as pool:
            futs = {pool.submit(poll_and_download, n, pid, out): n for n, pid, out in active}
            for fut in concurrent.futures.as_completed(futs):
                n = futs[fut]
                try:
                    results.append(fut.result())
                except Exception as exc:
                    log(f"FATAL {n}: {exc}")
                    errors.append((n, str(exc)))

    log("=== H3 SUMMARY ===")
    for r in sorted(results, key=lambda x: x["name"]):
        log(f"  OK {r['name']}: {r['size']} bytes, duration={probe_duration(Path(r['path']))}")
    if errors:
        for n, e in errors:
            log(f"  ERR {n}: {e}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
