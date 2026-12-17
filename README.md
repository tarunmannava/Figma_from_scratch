# Figma From Scratch (Software Factory Edition)

30-day-scale multiplayer infinite-canvas design tool built with a deterministic **Rust** core/server and a **TypeScript** web frontend.

## Workspace Layout
- `crates/canvas-core` — Pure deterministic scene graph, CRDT ops, camera math, and hit-testing
- `crates/canvas-wasm` — Thin `wasm-bindgen` wrapper for browser execution
- `crates/collab-server` — `axum` WebSocket multiplayer sync & health server
- `crates/verify-harness` — `proptest` invariants & Deterministic Simulation Testing (DST)
- `web/` — Strict TypeScript + Vite infinite-canvas shell (`bridge`, `renderer`, `ui`)
- `factory/` — Executable feature map & deterministic boundary rules
- `spec/formal/` — TLA+ formal protocol specifications
- `scripts/factory_check.py` — Zero-dependency factory verifier

## Quick Start
1. Run factory checks right away (Python 3.9+, zero external dependencies):
   ```sh
   python3 scripts/factory_check.py --check-toolchains
   ```
2. Install missing toolchains on macOS (if not already installed):
   - Rust (`rustup`): `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`
   - `wasm-pack`: `cargo install wasm-pack`
   - Node.js (22 LTS) via `brew install node` or nodejs.org
3. Run the full verification pipeline:
   ```sh
   npm install
   make check
   ```
