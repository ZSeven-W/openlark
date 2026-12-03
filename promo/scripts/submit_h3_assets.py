#!/usr/bin/env python3
"""Submit and download H3 live-action human clips & Music 3 soundtrack concurrently."""

import concurrent.futures
import json
import os
import subprocess
import sys
import time
import urllib.error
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
        },
    },
]


def http_json(method: str, url: str, payload: dict | None = None, timeout: int = 1200) -> dict:
    data = None if payload is None else json.dumps(payload).encode("utf-8")
    headers = {"Content-Type": "application/json"} if payload is not None else {}
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        raw = resp.read().decode("utf-8", errors="replace")
        return json.loads(raw)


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


def extract_url(data: dict) -> str | None:
    if isinstance(data.get("url"), str) and data["url"]:
        return data["url"]
    if isinstance(data.get("urls"), list) and data["urls"]:
        return data["urls"][0]
    outputs = data.get("outputs") or data.get("files") or data.get("result")
    if isinstance(outputs, dict):
        if isinstance(outputs.get("url"), str):
            return outputs["url"]
        for v in outputs.values():
            if isinstance(v, str) and ("/view" in v or v.endswith((".mp4", ".mp3", ".png"))):
                return v
    if isinstance(outputs, list) and outputs:
        first = outputs[0]
        if isinstance(first, str):
            return first
        if isinstance(first, dict) and isinstance(first.get("url"), str):
            return first["url"]
    return None


def log(msg: str) -> None:
    ts = time.strftime("%H:%M:%S")
    print(f"[{ts}] {msg}", flush=True)


def run_job(job: dict) -> dict:
    name = job["name"]
    out: Path = job["out"]
    if out.exists() and out.stat().st_size > 51200:
        log(f"{name}: already cached ({out.stat().st_size} bytes), skipping")
        return {"name": name, "path": str(out), "size": out.stat().st_size, "cached": True}

    url = f"{BASE}{job['endpoint']}"
    last_err = None
    for attempt in range(1, 3):
        try:
            # First try non-blocking wait=false so we can poll status reliably without HTTP idle drops.
            p_async = dict(job["payload"], wait=False)
            log(f"{name} (attempt {attempt}): POST {job['endpoint']} wait=false")
            res = http_json("POST", url, p_async, timeout=180)
            media_url = extract_url(res)
            if not media_url:
                job_id = res.get("id") or res.get("prompt_id") or res.get("task_id")
                if not job_id:
                    raise RuntimeError(f"unexpected async response: {res}")
                log(f"{name}: queued id={job_id}, polling /h3ai/status/{job_id}")
                deadline = time.monotonic() + 1800
                while time.monotonic() < deadline:
                    time.sleep(8)
                    st = http_json("GET", f"{BASE}/h3ai/status/{job_id}", None, timeout=60)
                    media_url = extract_url(st)
                    status_val = str(st.get("status", st.get("state", ""))).lower()
                    if media_url:
                        break
                    if status_val in ("failed", "error"):
                        raise RuntimeError(f"job {job_id} failed: {st}")
                if not media_url:
                    raise TimeoutError(f"job {job_id} timed out after 1800s")

            log(f"{name}: downloading {media_url}")
            download_file(media_url, out)
            sz = out.stat().st_size
            if sz <= 51200:
                raise RuntimeError(f"downloaded file too small: {sz} bytes")
            log(f"{name}: DONE ({sz} bytes) -> {out}")
            return {"name": name, "path": str(out), "size": sz, "cached": False}
        except Exception as exc:
            last_err = exc
            log(f"{name} async path failed ({exc}); trying wait=true fallback")
            try:
                p_sync = dict(job["payload"], wait=True)
                res = http_json("POST", url, p_sync, timeout=1500)
                media_url = extract_url(res)
                if not media_url:
                    raise RuntimeError(f"wait=true response lacked url: {res}")
                download_file(media_url, out)
                sz = out.stat().st_size
                if sz <= 51200:
                    raise RuntimeError(f"downloaded file too small: {sz} bytes")
                log(f"{name}: DONE via wait=true ({sz} bytes) -> {out}")
                return {"name": name, "path": str(out), "size": sz, "cached": False}
            except Exception as exc2:
                last_err = exc2
                log(f"{name} attempt {attempt} failed: {exc2}")
                time.sleep(5)
    raise RuntimeError(f"{name} failed permanently: {last_err}")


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
    log(f"Submitting {len(JOBS)} H3 jobs concurrently to {BASE}")
    results = []
    errors = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=len(JOBS)) as pool:
        futs = {pool.submit(run_job, job): job["name"] for job in JOBS}
        for fut in concurrent.futures.as_completed(futs):
            jname = futs[fut]
            try:
                results.append(fut.result())
            except Exception as exc:
                log(f"FATAL {jname}: {exc}")
                errors.append((jname, str(exc)))

    log("=== SUMMARY ===")
    for r in sorted(results, key=lambda x: x["name"]):
        dur = probe_duration(Path(r["path"]))
        log(f"  OK {r['name']}: {r['size']} bytes, duration={dur} ({r['path']})")
    if errors:
        for n, e in errors:
            log(f"  ERR {n}: {e}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
