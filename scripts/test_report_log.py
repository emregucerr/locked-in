#!/usr/bin/env python3
"""
Local smoke test for the backend upload pipeline.

Creates:
- a tiny JSONL payload (typing_segment + screenshot record)
- a 1x1 PNG screenshot file
- a zip containing the screenshot named by screenshot_id

Then:
- POST /report/log as multipart/form-data
- poll GET /report/log/jobs/{job_id} until succeeded/failed/timeout

Auth:
- If DEV_AUTH_BYPASS=true on backend, no Authorization header is needed.
- Otherwise set LOCKEDIN_TOKEN to a Clerk JWT or collector token (li_ct_...).
"""

from __future__ import annotations

import base64
import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
from pathlib import Path


PNG_1X1_TRANSPARENT_B64 = (
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8"
    "/w8AAn8B9p8c0QAAAABJRU5ErkJggg=="
)


def rfc3339(dt: datetime) -> str:
    if dt.tzinfo is None:
        raise ValueError("datetime must be timezone-aware")
    return dt.astimezone(timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z")


def http_request(method: str, url: str, headers: dict[str, str] | None = None, body: bytes | None = None) -> tuple[int, dict[str, str], bytes]:
    req = urllib.request.Request(url, method=method, data=body, headers=headers or {})
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            data = resp.read()
            return resp.status, dict(resp.headers.items()), data
    except urllib.error.HTTPError as e:
        data = e.read()
        return e.code, dict(e.headers.items()), data


def build_multipart(fields: list[tuple[str, str]], files: list[tuple[str, str, str, bytes]]) -> tuple[bytes, str]:
    boundary = "------------------------" + os.urandom(12).hex()
    crlf = b"\r\n"
    out = bytearray()

    for (name, value) in fields:
        out += b"--" + boundary.encode("ascii") + crlf
        out += f'Content-Disposition: form-data; name="{name}"'.encode("utf-8") + crlf
        out += crlf
        out += value.encode("utf-8") + crlf

    for (name, filename, content_type, content) in files:
        out += b"--" + boundary.encode("ascii") + crlf
        out += (
            f'Content-Disposition: form-data; name="{name}"; filename="{filename}"'.encode("utf-8")
            + crlf
        )
        out += f"Content-Type: {content_type}".encode("utf-8") + crlf
        out += crlf
        out += content + crlf

    out += b"--" + boundary.encode("ascii") + b"--" + crlf
    return bytes(out), f"multipart/form-data; boundary={boundary}"


@dataclass
class Config:
    base_url: str
    token: str | None
    out_dir: Path


def main() -> int:
    base_url = os.environ.get("LOCKEDIN_BASE_URL", "http://127.0.0.1:8080").rstrip("/")
    token = os.environ.get("LOCKEDIN_TOKEN")
    out_dir = Path(os.environ.get("LOCKEDIN_OUT_DIR", "./.local/upload-smoke")).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)

    cfg = Config(base_url=base_url, token=token, out_dir=out_dir)

    # Create fixture data.
    now = datetime.now(timezone.utc).replace(microsecond=0)
    window_start = now - timedelta(minutes=15)
    window_end = now
    shot_id = "shot-test-1"
    shot_ts = window_start + timedelta(minutes=1)

    png_path = cfg.out_dir / f"{shot_id}.png"
    png_bytes = base64.b64decode(PNG_1X1_TRANSPARENT_B64)
    png_path.write_bytes(png_bytes)

    zip_path = cfg.out_dir / "screenshots.zip"
    with zipfile.ZipFile(zip_path, "w", compression=zipfile.ZIP_STORED) as zf:
        zf.writestr(f"{shot_id}.png", png_bytes)

    events_path = cfg.out_dir / "events.jsonl"
    records = [
        {
            "type": "screenshot",
            "id": shot_id,
            "ts": rfc3339(shot_ts),
            "display_id": 1,
            "image_path": "",
            "sha256": "",
            "width": 1,
            "height": 1,
            "bytes": len(png_bytes),
            "context_ref": "ctx",
            "bundle_id": "com.example",
            "app_name": "ExampleApp",
            "window_title": "Example Window",
        },
        {
            "type": "typing_segment",
            "id": "seg-test-1",
            "started_at": rfc3339(shot_ts),
            "ended_at": rfc3339(shot_ts + timedelta(minutes=1)),
            "context_ref": "ctx",
            "key_count": 10,
            "close_reason": None,
            "bundle_id": "com.example",
            "app_name": "ExampleApp",
            "window_title": "Example Window",
        },
    ]
    events_path.write_text("".join(json.dumps(r, separators=(",", ":")) + "\n" for r in records), encoding="utf-8")

    fields = [
        ("window_start", rfc3339(window_start)),
        ("window_end", rfc3339(window_end)),
    ]
    files = [
        ("events_jsonl", "events.jsonl", "application/jsonl", events_path.read_bytes()),
        ("screenshots_zip", "screenshots.zip", "application/zip", zip_path.read_bytes()),
    ]

    body, content_type = build_multipart(fields, files)
    headers = {"Content-Type": content_type, "Accept": "application/json"}
    if cfg.token:
        headers["Authorization"] = f"Bearer {cfg.token}"

    status, _, resp_body = http_request("POST", f"{cfg.base_url}/report/log", headers=headers, body=body)
    print(f"POST /report/log -> HTTP {status}")
    print(resp_body.decode("utf-8", errors="replace"))
    if status != 202:
        return 2

    try:
        accepted = json.loads(resp_body.decode("utf-8"))
        job_id = accepted["job_id"]
    except Exception as e:
        print(f"Failed to parse response JSON: {e}")
        return 3

    # Poll job status.
    deadline = time.time() + 60
    while time.time() < deadline:
        time.sleep(1)
        st, _, body2 = http_request("GET", f"{cfg.base_url}/report/log/jobs/{urllib.parse.quote(job_id)}", headers=headers)
        if st != 200:
            print(f"GET /report/log/jobs/{job_id} -> HTTP {st}")
            continue
        j = json.loads(body2.decode("utf-8"))
        status_s = j.get("status")
        print(f"job {job_id}: {status_s}")
        if status_s in ("succeeded", "failed"):
            if status_s == "failed":
                print("error:", j.get("error"))
                return 4
            return 0

    print(f"Timed out waiting for job {job_id} to finish. This is expected if the worker isn't running.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

