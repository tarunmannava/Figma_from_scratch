#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

npm --prefix web run preview >/tmp/vite-preview.log 2>&1 &
SERVER_PID=$!
trap 'kill "$SERVER_PID" 2>/dev/null || true' EXIT

for _ in $(seq 1 30); do
  if curl -sSf http://127.0.0.1:4173 >/dev/null 2>&1; then
    break
  fi
  sleep 0.2
done

./node_modules/.bin/bombadil browser test \
  --headless \
  --exit-on-violation \
  --time-limit 6s \
  http://127.0.0.1:4173 \
  web/tests/bombadil/canvas.spec.ts
