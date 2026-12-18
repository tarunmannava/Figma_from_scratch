#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

mkdir -p factory/reports

BOMBADIL_TIME_LIMIT="${BOMBADIL_TIME_LIMIT:-16s}"
BOMBADIL_SPEC="${BOMBADIL_SPEC:-web/tests/bombadil/canvas.spec.ts}"
BOMBADIL_TRACE_PATH="${BOMBADIL_TRACE_PATH:-factory/reports/bombadil-trace.bin}"
BOMBADIL_SKIP_SCREENSHOTS="${BOMBADIL_SKIP_SCREENSHOTS:-0}"
COLLAB_DEV_TOKEN="${COLLAB_DEV_TOKEN:-ffs-bombadil-alice}"
COLLAB_DEV_PEER_TOKEN="${COLLAB_DEV_PEER_TOKEN:-ffs-bombadil-bob}"
COLLAB_DB="$(mktemp -t ffs-collab.XXXXXX).db"

if curl -sSf http://127.0.0.1:8787/health >/dev/null 2>&1; then
  echo "Port 8787 is already serving; Bombadil needs a fresh collab-server" >&2
  exit 1
fi
if curl -sSf http://127.0.0.1:4173 >/dev/null 2>&1; then
  echo "Port 4173 is already serving; Bombadil needs a fresh Vite preview server" >&2
  exit 1
fi

cargo build -p collab-server >/tmp/collab-build.log 2>&1
TARGET_DIR="$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
COLLAB_BIN="$TARGET_DIR/debug/collab-server"
if [ ! -x "$COLLAB_BIN" ]; then
  echo "collab-server binary missing at $COLLAB_BIN" >&2
  cat /tmp/collab-build.log >&2 || true
  exit 1
fi
COLLAB_DB="$COLLAB_DB" COLLAB_DEV_TOKEN="$COLLAB_DEV_TOKEN" COLLAB_DEV_PEER_TOKEN="$COLLAB_DEV_PEER_TOKEN" \
  "$COLLAB_BIN" >/tmp/collab-server.log 2>&1 &
COLLAB_PID=$!
node scripts/collab_presence_peer.mjs >/tmp/collab-peer.log 2>&1 &
PEER_PID=$!

npm --prefix web run preview >/tmp/vite-preview.log 2>&1 &
SERVER_PID=$!
trap 'kill "$SERVER_PID" "$COLLAB_PID" "$PEER_PID" 2>/dev/null || true; rm -f "$COLLAB_DB" "$COLLAB_DB-shm" "$COLLAB_DB-wal"' EXIT

SERVER_READY=0
for _ in $(seq 1 50); do
  if curl -sSf http://127.0.0.1:4173 >/dev/null 2>&1; then
    SERVER_READY=1
    break
  fi
  sleep 0.2
done

if [ "$SERVER_READY" -ne 1 ]; then
  echo "Vite preview server failed to start on 127.0.0.1:4173:" >&2
  cat /tmp/vite-preview.log >&2 || true
  exit 1
fi

COLLAB_READY=0
for _ in $(seq 1 50); do
  if curl -sSf http://127.0.0.1:8787/health >/dev/null 2>&1; then
    COLLAB_READY=1
    break
  fi
  sleep 0.2
done

if [ "$COLLAB_READY" -ne 1 ]; then
  echo "collab-server failed to start on 127.0.0.1:8787:" >&2
  cat /tmp/collab-server.log >&2 || true
  cat /tmp/collab-build.log >&2 || true
  exit 1
fi

BOMBADIL_ARGS=(
  browser test
  --headless
  --exit-on-violation
  --time-limit "$BOMBADIL_TIME_LIMIT"
  --output-path "$BOMBADIL_TRACE_PATH"
  --output-path-overwrite
)

OS_NAME="$(uname -s)"
if [ "$OS_NAME" = "Linux" ] || [ "${BOMBADIL_NO_SANDBOX:-0}" = "1" ]; then
  BOMBADIL_ARGS+=(--no-sandbox)
fi

./node_modules/.bin/bombadil "${BOMBADIL_ARGS[@]}" \
  http://127.0.0.1:4173 \
  "$BOMBADIL_SPEC"

if [ "$BOMBADIL_SKIP_SCREENSHOTS" = "1" ]; then
  exit 0
fi

CHROME_BIN="${CHROME_BIN:-}"
if [ -z "$CHROME_BIN" ]; then
  if [ -x "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" ]; then
    CHROME_BIN="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
  else
    CHROME_BIN="$(command -v google-chrome || command -v chromium-browser || command -v chromium || true)"
  fi
fi

if [ -z "$CHROME_BIN" ] || [ ! -x "$CHROME_BIN" ]; then
  echo "Chrome is required to capture fresh UI screenshots" >&2
  exit 1
fi

rm -f factory/reports/latest-ui.png factory/reports/latest-hub.png factory/reports/latest-editor.png
STAMP="$(date +%s)"

capture_shot() {
  local out="$1"
  local url="$2"
  local args=(
    --headless
    --disable-gpu
    --window-size=1280,800
    --virtual-time-budget=2000
    --screenshot="factory/reports/${out}"
  )
  if [ "$OS_NAME" = "Linux" ] || [ "${BOMBADIL_NO_SANDBOX:-0}" = "1" ]; then
    args+=(--no-sandbox)
  fi
  if ! "$CHROME_BIN" "${args[@]}" "$url" >/dev/null 2>&1; then
    echo "Chrome screenshot failed for ${url}" >&2
    exit 1
  fi
  if [ ! -s "factory/reports/${out}" ]; then
    echo "Screenshot missing or empty: factory/reports/${out}" >&2
    exit 1
  fi
  local mtime
  mtime="$(stat -f %m "factory/reports/${out}" 2>/dev/null || stat -c %Y "factory/reports/${out}")"
  if [ "$mtime" -lt "$STAMP" ]; then
    echo "Screenshot is stale: factory/reports/${out}" >&2
    exit 1
  fi
}

capture_shot latest-ui.png http://127.0.0.1:4173
capture_shot latest-hub.png http://127.0.0.1:4173
capture_shot latest-editor.png "http://127.0.0.1:4173/?view=editor"
