#!/usr/bin/env bash
set -euo pipefail

PLIST_NAME="com.ahmetemre.productivitycollector.plist"
SRC_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET_DIR="$HOME/Library/LaunchAgents"

mkdir -p "$TARGET_DIR"
cp "$SRC_DIR/$PLIST_NAME" "$TARGET_DIR/$PLIST_NAME"
launchctl unload "$TARGET_DIR/$PLIST_NAME" >/dev/null 2>&1 || true
launchctl load "$TARGET_DIR/$PLIST_NAME"

echo "LaunchAgent installed at $TARGET_DIR/$PLIST_NAME"
