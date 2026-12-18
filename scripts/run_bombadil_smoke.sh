#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

mkdir -p factory/reports

BOMBADIL_TIME_LIMIT="${BOMBADIL_TIME_LIMIT:-6s}"

npm --prefix web run preview >/tmp/vite-preview.log 2>&1 &
SERVER_PID=$!
trap 'kill "$SERVER_PID" 2>/dev/null || true' EXIT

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

BOMBADIL_ARGS=(
  browser test
  --headless
  --exit-on-violation
  --time-limit "$BOMBADIL_TIME_LIMIT"
  --output-path factory/reports/bombadil-trace.bin
  --output-path-overwrite
)

OS_NAME="$(uname -s)"
if [ "$OS_NAME" = "Linux" ] || [ "${BOMBADIL_NO_SANDBOX:-0}" = "1" ]; then
  BOMBADIL_ARGS+=(--no-sandbox)
fi

./node_modules/.bin/bombadil "${BOMBADIL_ARGS[@]}" \
  http://127.0.0.1:4173 \
  web/tests/bombadil/canvas.spec.ts

CHROME_BIN="${CHROME_BIN:-}"
if [ -z "$CHROME_BIN" ]; then
  if [ -x "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" ]; then
    CHROME_BIN="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
  else
    CHROME_BIN="$(command -v google-chrome || command -v chromium-browser || command -v chromium || true)"
  fi
fi

if [ -n "$CHROME_BIN" ] && [ -x "$CHROME_BIN" ]; then
  CHROME_ARGS=(
    --headless
    --disable-gpu
    --window-size=1280,800
    --virtual-time-budget=1500
    --screenshot=factory/reports/latest-ui.png
  )
  if [ "$OS_NAME" = "Linux" ] || [ "${BOMBADIL_NO_SANDBOX:-0}" = "1" ]; then
    CHROME_ARGS+=(--no-sandbox)
  fi
  "$CHROME_BIN" "${CHROME_ARGS[@]}" http://127.0.0.1:4173 >/dev/null 2>&1 || true
fi
