# Product & Engineering Vision (`VISION.md`)

> Single source of truth across sessions. Agents read this file instead of asking the user to repeat requirements. Update only via Retrospective checkpoints and commit every change.

## 1. North Star
Build a 30-day-scale, multiplayer infinite-canvas design tool (like Figma) with a deterministic **Rust** engine/server and a thin, crisp **TypeScript** workbench—developed via a high-trust **Software Factory** where every change is verified by deterministic boundaries, property/DST tests, and Bombadil UI exploration.

## 2. Non-Negotiable Product Invariants
1. **Multi-Project Isolation (`F1.3`)**: Never treat the app as a single global document. Every project has a validated `ProjectId`, isolated CRDT document, isolated WebSocket room (`/ws/v1/projects/:id`), and independent `SaveStatus` (`Saved` / `UnsavedChanges` / `Saving` / `SaveError`).
2. **Ephemeral vs. Persistent State**: Collaborator cursors and live drag previews stay ephemeral; only committed `Command -> Op` mutations touch `project_ops` or mark a project `UnsavedChanges`.
3. **Deterministic Brain (`crates/canvas-core`)**: Same ops in any arrival order converge to the exact same `state_hash()`. Zero wall-clock, zero `HashMap`/`HashSet`, zero I/O, zero `unsafe`/`unwrap`/`panic!()`.
4. **Durable UI (`web/`)**: Fixed 4-zone workbench (`topbar`, `layers`, `canvas-stage`, `inspector`) + CSS variables in `tokens.css`. UI/renderer are read-only projections of engine snapshots; all edits go through typed `Command`s.
5. **Security & API Discipline**: Follow `docs/API_AND_SECURITY.md` (server-derived `ClientId`, per-project roles, `64 KiB` frame bounds, structured `{ code, message }` errors, mandatory adversarial negative tests) and `docs/DB_AND_VERSIONING.md` (SQLite forward-only migrations + close/reopen replay proof).

## 3. High-Level Phases
- **Phase 0 (Done)**: Software factory harness, pure `canvas-core`, `canvas-wasm` bridge, `collab-server` skeleton, `verify-harness`, locked 4-zone workbench, Bombadil & pre-push gates.
- **Phase 1 (Current — Core Multi-Project & Canvas Engine)**: Multi-project SQLite store + secure REST/WS rooms + multi-project UI (`F1.3`), hierarchical scene tree & cycle-free reparenting (`F1.1`), spatial index & drag/resize gizmos (`F1.2`).
- **Phase 2 (Sync & History)**: Snapshot compaction, offline `IndexedDB` draft buffer, reconnect catch-up, ephemeral cursors (`F2.1`), per-user transaction undo/redo (`F2.2`).
- **Phase 3 (Authoring Depth)**: Auto-layout, vector paths, styling inspector (`F3.1`).
- **Phase 4 (Scale & Release)**: Renderer batching, long-run Bombadil/DST fuzzing (`F4.1`).

## 4. Success Metrics
- `make check` exits `0` (0 clippy/ESLint/TS warnings, 0 Bombadil violations).
- Every active feature has runnable `test_commands` in `factory/feature_map.json` and 0 unmapped files.
- Every DB/API slice passes close-reopen replay and adversarial negative security tests.
