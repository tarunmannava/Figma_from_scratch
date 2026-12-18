# Vision (`VISION.md`)

## North Star
30-day multiplayer infinite-canvas design tool (Figma-like) built with a deterministic **Rust** engine/server and a thin **TypeScript** workbench under a high-trust **Software Factory**.

## Non-Negotiable Invariants
1. **Multi-Project Isolation (`F1.3`)**: Every project has a validated `ProjectId`, isolated CRDT `Document`, isolated `/ws/v1/projects/:id` room, and independent `SaveStatus` (`Saved` / `UnsavedChanges` / `Saving` / `SaveError`).
2. **Ephemeral vs. Persistent State**: Cursors and live drag previews stay ephemeral; only committed `Command -> Op` edits touch `project_ops` or `UnsavedChanges`.
3. **Pure Deterministic Core (`canvas-core`)**: Any op delivery order converges to the same `state_hash()`. Zero clock, `HashMap`, I/O, `unsafe`, `unwrap()`, or `panic!()`.
4. **Multi-View App Shell (`web/`)**: `tokens.css`-styled **Projects Hub** (all projects, independent `SaveStatus` badges, node counts, Create/Open/Delete, reload persistence via `localStorage`/`IndexedDB` + optional `collab-server`) and **Editor** (active project name, New project, 4-zone workbench). Other projects are chosen on the Hub, not listed inside the editor. UI features ship as vertical slices with visible controls; mutations go through `Command`s.
5. **Secure APIs & Replayable SQLite**: Project-scoped `/api/v1/...` routes, server-derived `ClientId`, role checks (`Owner`/`Editor`/`Viewer`), `64 KiB` frame bounds, forward-only `migrations/*.sql`, and close/reopen replay proofs.

## Phases
- **Phase 0 (Done)**: Software factory, `canvas-core`, `canvas-wasm`, `collab-server`, `verify-harness`, 4-zone workbench, Bombadil, pre-push hooks.
- **Phase 1 (Active)**: Multi-project SQLite + auth/rooms + UI (`F1.3`), scene tree & reparenting (`F1.1`), spatial index & drag/resize (`F1.2`).
- **Phase 2**: Snapshot compaction, offline `IndexedDB`, reconnect catch-up, cursors (`F2.1`), per-user undo/redo (`F2.2`).
- **Phase 3–4**: Auto-layout, vector paths, inspector (`F3.1`), renderer batching & release fuzzing (`F4.1`).

## Success Gate
`make check` exits `0` with 0 warnings, 0 unmapped files, and adversarial/replay proofs passing on every change.
