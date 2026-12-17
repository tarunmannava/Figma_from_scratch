# Phase 0 Plan & 30-Day Software Factory Roadmap

## 1. Software-Factory Principles
This repository uses a deterministic **software-factory** architecture:
- **Deterministic Core (`crates/canvas-core`)**: Pure Rust scene graph, CRDT ops, camera math, and hit-testing. Zero wall-clock time, zero unseeded randomness, zero `HashMap`/`HashSet` iteration nondeterminism, zero I/O or async runtime dependencies.
- **Hard Boundary Lints (`factory/boundaries.json`)**: Automated checks block forbidden imports, `unsafe`, `unwrap()`, `expect()`, `panic!()`, and cross-layer leakage (e.g., `web/src/renderer` cannot import `bridge/engine` or networking APIs).
- **Executable Feature Map (`factory/feature_map.json`)**: Every feature declares its owner, file paths, required symbols, and verification gates. `scripts/factory_check.py` fails CI if a scaffolded/verified feature drifts from code.
- **Multi-Tier Verification**:
  1. Unit tests (`canvas-core`)
  2. Property-based tests (`verify-harness` + `proptest`)
  3. Deterministic Simulation Testing (DST) with seeded PRNG and adversarial packet reordering/duplication
  4. Formal TLA+ state-machine specs (`spec/formal/crdt_sync.tla`)

## 2. Phase 0 Exit Criteria (Days 1–3)
- [x] Monorepo & strict Cargo workspace lints (`unsafe_code = "forbid"`, `unwrap_used = "deny"`, `panic = "deny"`)
- [x] `canvas-core`: `ClientId`, `LamportClock`, `OpId`, `NodeId`, `Lww<T>`, `Camera`, `SceneGraph`, `Document::dispatch`, `Document::apply_op`, `Document::state_hash`
- [x] `canvas-wasm`: `CanvasEngine` thin WASM adapter
- [x] `collab-server`: `axum` WebSocket + `/health` room skeleton
- [x] `verify-harness`: `proptest` invariants + `run_dst_convergence_simulation`
- [x] `web`: strict TypeScript + Vite infinite-canvas viewport (`CanvasBridge`, `renderScene`, `mountCanvasApp`)
- [x] `factory`: `boundaries.json`, `feature_map.json`, `scripts/factory_check.py`, `.github/workflows/factory.yml`
- [x] Local toolchain install & first green `make check` (`rustup`, `wasm-pack`, `node`/`npm`)

## 3. 30-Day Execution Schedule
- **Phase 0 (Days 1–3) — Foundation & Factory Harness**: Deterministic boundaries, core CRDT/scene skeleton, WASM/server/web shells, DST & TLA+ harness.
- **Phase 1 (Days 4–11) — Single-Player Canvas & Tree Engine**: Fractional-index z-ordering, cycle-free tree reparenting (`F1.1`), spatial R-tree/grid index, selection/marquee/transform gizmos (`F1.2`), multi-project registry & per-project saved status (`F1.3`), wired end-to-end through `canvas-wasm`.
- **Phase 2 (Days 12–22) — Multiplayer Sync & History**: Per-project snapshot compaction, reconnect catch-up, live presence cursors (`F2.1`), per-user undo/redo transaction inverse ops (`F2.2`), DST fault-injection suite.
- **Phase 3 (Days 23–27) — Design Authoring Depth**: Auto-layout constraints, vector paths, fill/stroke inspector (`F3.1`).
- **Phase 4 (Days 28–30) — Rendering Performance & Release Gate**: WebGL2/Canvas2D batching, E2E browser determinism tests, CI release gate (`F4.1`).

## 4. Product Invariant: Multi-Project Isolation & Saved Status
The system must never treat the workspace as a single global document:
1. Every project has a distinct `ProjectId`, isolated `Document` state, and isolated WebSocket room (`/ws/:project_id`)—zero cross-project op leakage.
2. Each project maintains an explicit saved status state machine (`Saved` / `UnsavedChanges` / `Saving` / `SaveError`) tied to `persisted_hash == current_hash` (and persisted op-log/snapshot sequence), preserved across project switching and reloads.
