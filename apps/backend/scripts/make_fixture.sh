#!/usr/bin/env bash
set -euo pipefail

out_dir="${1:-./.local/fixture}"
mkdir -p "$out_dir"

python3 - <<'PY' "$out_dir"
import base64
import json
import os
import sys
from datetime import datetime, timedelta, timezone

out_dir = sys.argv[1]
now = datetime.now(timezone.utc).replace(microsecond=0)
start = now - timedelta(minutes=15)
end = now
s1 = start + timedelta(minutes=1)
s2 = start + timedelta(minutes=2)

def rec(o): return json.dumps(o, separators=(",", ":"))

events = []
events.append({
  "type":"screenshot",
  "id":"shot-1",
  "ts": s1.isoformat().replace("+00:00","Z"),
  "display_id": 1,
  "image_path":"", "sha256":"", "width":1, "height":1, "bytes":67,
  "context_ref":"ctx",
  "bundle_id":"com.example",
  "app_name":"ExampleApp",
  "window_title":"Example Window"
})
events.append({
  "type":"screenshot",
  "id":"shot-2",
  "ts": s2.isoformat().replace("+00:00","Z"),
  "display_id": 1,
  "image_path":"", "sha256":"", "width":1, "height":1, "bytes":67,
  "context_ref":"ctx",
  "bundle_id":"com.example",
  "app_name":"ExampleApp",
  "window_title":"Example Window"
})
events.append({
  "type":"typing_segment",
  "id":"seg-1",
  "started_at": s1.isoformat().replace("+00:00","Z"),
  "ended_at": s2.isoformat().replace("+00:00","Z"),
  "context_ref":"ctx",
  "key_count": 42,
  "close_reason": None,
  "bundle_id":"com.example",
  "app_name":"ExampleApp",
  "window_title":"Example Window"
})

events_path = os.path.join(out_dir, "events.jsonl")
with open(events_path, "w", encoding="utf-8") as f:
  for e in events:
    f.write(rec(e) + "\n")

# 1x1 transparent PNG
png_b64 = (
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8"
  "/w8AAn8B9p8c0QAAAABJRU5ErkJggg=="
)
png = base64.b64decode(png_b64)
for shot_id in ["shot-1", "shot-2"]:
  with open(os.path.join(out_dir, f"{shot_id}.png"), "wb") as f:
    f.write(png)

print("window_start=" + start.isoformat().replace("+00:00","Z"))
print("window_end=" + end.isoformat().replace("+00:00","Z"))
print("events_jsonl=" + events_path)
print("screenshots_dir=" + out_dir)
PY

(
  cd "$out_dir"
  rm -f screenshots.zip
  zip -q screenshots.zip shot-1.png shot-2.png
)

echo "screenshots_zip=$out_dir/screenshots.zip"

