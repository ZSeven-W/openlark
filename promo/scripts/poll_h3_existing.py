#!/usr/bin/env python3
"""Poll already-queued H3 jobs without re-submitting, and download completed media."""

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

EXISTING_JOBS = [
    ("s1_commute", "5d76c4eb-2d03-468c-8edc-368097b95824", OUT_DIR / "h3_s1_commute.mp4"),
    ("s2_office", "1487a05e-7e73-46a8-b12b-ca39484e2e25", OUT_DIR / "h3_s2_office.mp4"),
    ("s3_meeting", "b64dc4ec-2a34-42b2-9995-0847ae41b028", OUT_DIR / "h3_s3_meeting.mp4"),
    ("s4_cafe", "7c459aa5-88a2-4e31-8f0e-72a4645748e2", OUT_DIR / "h3_s4_cafe.mp4"),
    ("h3_bgm", "a97ce7bd-a3dc-4a65-b052-6786aec19f4f", OUT_DIR / "h3_bgm.mp3"),
]


def log(msg: str) -> None:
    print(f"[{time.strftime('%H:%M:%S')}] {msg}", flush=True)


def http_get_json(url: str, timeout: int = 60) -> dict:
    req = urllib.request.Request(url, method="GET")
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8", errors="replace"))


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
                q = urllib.parse.urlencode(
                    {
                        "filename": val["filename"],
                        "subfolder": val.get("subfolder", ""),
                        "type": val.get("type", "output"),
                    }
                )
                return f"/view?{q}"
        elif isinstance(val, list) and val:
            first = val[0]
            if isinstance(first, str) and first:
                return first
            if isinstance(first, dict):
                if isinstance(first.get("url"), str) and first["url"]:
                    return first["url"]
                if "filename" in first:
                    q = urllib.parse.urlencode(
                        {
                            "filename": first["filename"],
                            "subfolder": first.get("subfolder", ""),
                            "type": first.get("type", "output"),
                        }
                    )
                    return f"/view?{q}"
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


def poll_one(name: str, job_id: str, out: Path) -> dict:
    if out.exists() and out.stat().st_size > 51200:
        log(f"{name}: already cached ({out.stat().st_size} bytes)")
        return {"name": name, "path": str(out), "size": out.stat().st_size}

    log(f"{name}: polling /h3ai/status/{job_id}")
    deadline = time.monotonic() + 3600
    last_state = None
    while time.monotonic() < deadline:
        try:
            st = http_get_json(f"{BASE}/h3ai/status/{job_id}", timeout=60)
        except Exception as exc:
            log(f"{name}: transient status error: {exc}")
            time.sleep(8)
            continue

        state = str(st.get("state", st.get("status", ""))).lower()
        if state != last_state:
            log(f"{name}: state -> {state or st}")
            last_state = state

        if state in ("failed", "error"):
            raise RuntimeError(f"{name} ({job_id}) failed: {json.dumps(st, ensure_ascii=False)}")

        media_url = extract_media_url(st)
        if media_url:
            log(f"{name}: downloading {media_url}")
            download_file(media_url, out)
            sz = out.stat().st_size
            if sz <= 51200:
                raise RuntimeError(f"{name} downloaded only {sz} bytes")
            log(f"{name}: DONE ({sz} bytes) -> {out}")
            return {"name": name, "path": str(out), "size": sz}

        if state in ("done", "completed", "success", "finished"):
            raise RuntimeError(f"{name} completed without extractable URL: {json.dumps(st, ensure_ascii=False)}")

        time.sleep(8)

    raise TimeoutError(f"{name} ({job_id}) timed out after 3600s")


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
    results = []
    errors = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=len(EXISTING_JOBS)) as pool:
        futs = {pool.submit(poll_one, n, jid, out): n for n, jid, out in EXISTING_JOBS}
        for fut in concurrent.futures.as_completed(futs):
            n = futs[fut]
            try:
                results.append(fut.result())
            except Exception as exc:
                log(f"FATAL {n}: {exc}")
                errors.append((n, str(exc)))

    log("=== POLL SUMMARY ===")
    for r in sorted(results, key=lambda x: x["name"]):
        log(f"  OK {r['name']}: {r['size']} bytes, duration={probe_duration(Path(r['path']))}")
    if errors:
        for n, e in errors:
            log(f"  ERR {n}: {e}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
