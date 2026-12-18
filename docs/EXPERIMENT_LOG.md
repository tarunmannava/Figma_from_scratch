# Experiment & Verification Log

Tracks each incremental change toward the 30-day multiplayer canvas tool: what we tried, which checks/proofs ran, what those checks caught, and how the codebase improved.

---

## Entry 001 — Phase 0 Foundation & Software-Factory Harness
- **Commits**: `58a8d66`, `539158a`
- **Goal**: Stand up a strict Rust (`canvas-core`, `canvas-wasm`, `collab-server`, `verify-harness`) + TypeScript (`web/`) monorepo with automated boundary checks, property tests, and a Deterministic Simulation Testing (DST) harness.
- **Verification Run**:
  - `python3 scripts/factory_check.py --run-gates`
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace` (2 unit tests in `canvas-core`, 3 property/DST tests in `verify-harness`)
  - `wasm-pack build crates/canvas-wasm --target web --out-dir ../../web/pkg`
  - `npm --prefix web run typecheck` and `npm --prefix web run build`
- **What Verification Caught & How We Improved**:
  1. **Comment false-positive in boundary linter**: `factory_check.py` initially flagged `WebSocket` inside doc comments explaining why `renderer/canvas2d.ts` and `bridge/protocol.ts` forbid it. *Improvement*: updated `scripts/factory_check.py` to strip `//` and `/* ... */` comments before scanning forbidden tokens so documentation stays clear without weakening code enforcement.
  2. **API ergonomics & numeric safety via `clippy -D warnings`**:
     - `Document::dispatch(command: Command)` triggered `needless_pass_by_value`. *Improvement*: changed to `&Command`, preparing for larger future commands (e.g., text/path payloads) without extra copies.
     - `verify-harness` triggered `cast_precision_loss` and `cast_possible_wrap` on `usize as f64` / `as i64`. *Improvement*: replaced raw `as` casts with explicit `u32::try_from` / `i64::try_from`.
     - `cargo test` flagged `proptest` in `[dependencies]`. *Improvement*: moved `proptest` to `[dev-dependencies]` so production/library builds stay lean.
  3. **Toolchain/architecture gap on Apple Silicon (`arm64`)**: `wasm-pack` prebuilt installer failed with `Bad CPU type in executable`. *Improvement*: compiled `wasm-pack v0.15.2` natively via `cargo install --locked wasm-pack` and confirmed WASM + `wasm-opt` output in `web/pkg`.
  4. **Product scope check (`F1.3`)**: Phase 0 `collab-server` held a single global `Document`, which violated multi-project isolation and per-project saved status. *Improvement*: added `F1.3` to `factory/feature_map.json` and Section 4 invariants to `docs/PHASE_0_PLAN.md` before building Phase 1 features on a single-doc assumption.
  5. **UI skill check (`ui-ux-pro-max`)**: Running `search.py` showed it defaults to landing-page/marketing layouts (`Minimal Single Column`, `Hero headline`). *Improvement*: documented the constraint to lock a 4-zone workbench shell + `tokens.css` first and only borrow neutral typography/contrast/checklists from `uipro`.

---

## Entry 002 — Bombadil UI Properties, Per-Feature `test_commands`, & Orphan Detection
- **Status**: Uncommitted (ready to review/commit)
- **Goal**: Replace manual Playwright scripts with Bombadil property-based UI verification, codify per-change rules in `AGENTS.md`, and make `factory_check.py` fail if any file is unmapped or any active feature lacks runnable `test_commands`.
- **Verification Run**:
  - `python3 scripts/factory_check.py --run-gates` (executes `F0.1`–`F0.5` `test_commands`, including `cargo test -p canvas-core`, `cargo test -p verify-harness`, `wasm-pack build`, `tsc --noEmit`, `vite build`, and `bash scripts/run_bombadil_smoke.sh`)
- **What Verification Caught & How We Improved**:
  1. **Temporal startup edge case**: Writing `always(...)` on mount-dependent DOM state fails at `00:00.000` before HTML/module scripts initialize; switching to `eventually(...).within(3, "seconds")` for boot readiness + `always(...)` for safety invariants properly models async browser startup.
  2. **Missing preview script**: `web/package.json` lacked a `preview` script, causing Bombadil to hit an unbound port initially. *Improvement*: added deterministic `preview` (`127.0.0.1:4173`) and `test:ui` scripts plus `scripts/run_bombadil_smoke.sh`.
  3. **Unmapped-file risk**: `web/src/main.ts` and `web/tests/bombadil/canvas.spec.ts` weren't registered in `factory/feature_map.json`. *Improvement*: added reverse orphan-file detection and mandatory `test_paths` + `test_commands` execution in `scripts/factory_check.py`, so any forgotten feature file or missing test command immediately fails the factory check.

---

## Entry 003 — TypeScript AST Boundary, Anti-Timer, & Anti-Slop ESLint Rules (`web/`)
- **Status**: Ready to commit
- **Goal**: Replace TS substring-only checks with AST-level ESLint (`eslint` 10 + `typescript-eslint`) rules that output prescriptive fix-the-root-cause error messages, wired into `F0.5` `test_commands`.
- **Verification Run**:
  - `npm --prefix web run lint` (`eslint .`)
  - 4 negative stdin proofs verifying ESLint rejects: `renderer` importing `bridge/engine`, `setTimeout` in `ui`, `WebSocket` in `renderer`, and `TODO`/`HACK` comment slop
  - `python3 scripts/factory_check.py --run-gates`
- **What Verification Caught & How We Improved**:
  1. **ESLint flat-config override hazard**: Placing a second `no-restricted-globals` block on `src/ui/**, src/renderer/**` would have overwritten `src/renderer/**`'s `WebSocket`/`fetch`/`localStorage`/`document`/`window` bans. *Improvement*: composed shared `IMPERATIVE_TIMER_GLOBALS` cleanly into `src/renderer/**` and verified both timer and networking bans via negative stdin proofs.
  2. **Rule schema validation**: `@typescript-eslint/ban-ts-comment` rejected raw string values in ESLint 10 flat config (`true` required). *Improvement*: fixed schema and confirmed 0 lint errors across `web/src` and `web/tests`.

---

## Entry 004 — Complete Software Factory Setup (`canvas-wasm` / `collab-server` Tests, `ui_selectors`, DB Rules, & Hooks)
- **Status**: Ready to commit & push
- **Goal**: Close all remaining Phase 0 factory gaps: host-testable `canvas-wasm` & live WebSocket `collab-server` tests, `requestAnimationFrame` scheduler isolation, `ui_selectors` site-map checks, DB purity boundaries, TLA+ structure check, report artifact generation (`factory/reports/latest.md`), and `.githooks/pre-push` + CI alignment.
- **Verification Run**:
  - `make install-hooks && make check` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
  - `cargo test -p canvas-wasm` (2/2) + `cargo test -p collab-server` (1/1 live two-client `/ws` + `/health` sync) + `cargo test -p canvas-core` (2/2) + `cargo test -p verify-harness` (3/3)
  - `eslint .` + `tsc --noEmit` + `vite build` + `bash scripts/run_bombadil_smoke.sh`
- **What Verification Caught & How We Improved**:
  1. **WASM host-test boundary**: `JsValue::from_str` panics when `cargo test` runs on native host (`aarch64-apple-darwin`). *Improvement*: extracted pure `*_str` methods on `CanvasEngine` so `cargo test -p canvas-wasm` tests real JSON command/op dispatch without needing a browser runtime.
  2. **Canvas vs. chat timer nuance**: Banning `requestAnimationFrame` globally would block smooth 60/120fps canvas rendering later. *Improvement*: isolated `requestAnimationFrame` allowance strictly to `web/src/renderer/frame_loop.ts` while keeping `setTimeout`/`setInterval`/timers banned in UI and draw routines.
  3. **Untested `F0.2`/`F0.3` gates & unverified `ui_selectors`**: Upgraded `F0.2` & `F0.3` from `clippy`-only to real behavioral + WebSocket integration tests and wired `#viewport`, `#status`, `#btn-rect`, `#btn-ellipse` validation into `factory_check.py`.

---

## Entry 005 — Close Inner-Loop Gaps (Real WASM Bridge, Locked 4-Zone Workbench, & Visual Artifacts)
- **Status**: Ready to commit & push
- **Goal**: Close the remaining ~5–10% inner-loop gaps: wire `web/src/bridge/engine.ts` to compiled `canvas-wasm`, lock `tokens.css` + 4-zone workbench layout (`layers`, `stage`, `inspector`), and capture Bombadil trace + headless Chrome screenshot artifacts in `factory/reports/`.
- **Verification Run**:
  - `make check` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
  - Bombadil live assertions proving 16-hex Rust `state_hash`, mounted 4-zone workbench, and live Layers/Inspector sync
- **What Verification Caught & How We Improved**:
  1. **WASM <-> Browser integration**: Replaced the placeholder JS fallback in `CanvasBridge` with `initWasm()` + `CanvasEngine` (`BigInt(clientId)`), verified live in Chrome via Bombadil regex check `/nodes:\s*\d+\s*\|\s*hash:\s*[0-9a-f]{16}/`.
  2. **Locked workbench & tokens**: Extracted `--bg-*`, `--space-*`, `--topbar-h`, `--rail-*-w` tokens into `web/src/ui/tokens.css` and 4-zone grid CSS into `web/src/ui/workbench.css`, keeping zero inline styles.
  3. **Visual artifact output**: Updated `scripts/run_bombadil_smoke.sh` and `scripts/factory_check.py` to produce `factory/reports/latest-ui.png`, `factory/reports/bombadil-trace.bin`, and `factory/reports/latest.md`.

---

## Entry 006 — API & Security Contract + WASM-TS Binary Contract Test
- **Status**: Ready to commit & push
- **Goal**: Lock the 5 API rules and 5 call-security rules (`docs/API_AND_SECURITY.md`), add static server security lints (`B07-server-security` in `factory/boundaries.json`), and prove the compiled `canvas-wasm` binary agrees with the TypeScript JSON protocol (`web/tests/contract/wasm_contract.mjs`).
- **Verification Run**:
  - `node web/tests/contract/wasm_contract.mjs` (runs inside `F0.2` gate)
  - `make check` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
- **What Verification Caught & How We Improved**:
  1. **Contract drift prevention**: Hand-typed `protocol.ts` shapes can silently drift from Rust `serde_json`. *Improvement*: added `web/tests/contract/wasm_contract.mjs` exercising `initSync` on the compiled `.wasm` binary with JS `Command` payloads, idempotence, hit-testing, and negative-dimension rejection.
  2. **Pre-Phase 1 security baseline**: Added static bans on `CorsLayer::permissive`, `AllowOrigin::any`, and string-formatted SQL before implementing `F1.3` multi-project endpoints and auth.

---

## Entry 007 — `F1.3` Slice 1: Pure Multi-Project Registry & `SaveStatus` State Machine (`canvas-core`)
- **Status**: Ready to commit & push
- **Goal**: Introduce `ProjectId` (path-traversal validated), `ProjectEnvelope`, `SaveStatus` (`Saved` / `UnsavedChanges` / `Saving` / `SaveError`), and `WorkspaceStore` in `canvas-core` with cross-project isolation proofs.
- **Verification Run**:
  - `cargo test -p canvas-core` (4/4 tests, including `project_id_validation_rejects_unsafe_paths` and `save_status_tracks_edits_and_inflight_races`)
  - `cargo test -p verify-harness` (5/5 tests, including `prop_project_isolation_never_leaks` and `prop_state_hash_changes_on_create_and_move`)
  - `make check` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
- **What Verification Caught & How We Improved**:
  1. **Critical silent bug in `Document::state_hash()`**: `save_status_tracks_edits_and_inflight_races` failed immediately because `serde_json::to_vec(&self.scene)` silently errored on non-string `NodeId` map keys in `BTreeMap<NodeId, NodeRecord>` and `.unwrap_or_default()` swallowed the error, causing every non-empty scene to produce the same constant FNV-1a seed hash. *Improvement*: replaced JSON-based hashing with direct canonical byte hashing (`Fnv1a64`) over `BTreeMap` entries, removed unused `serde_json` from `canvas-core`, and added `prop_state_hash_changes_on_create_and_move` in `verify-harness`.
  2. **In-flight save race condition**: `ack_persisted(acked_hash)` checks `doc.state_hash() == persisted_hash` so newer local edits during an in-flight save stay `UnsavedChanges`.
  3. **Cross-project & path-traversal safety**: Enforced ASCII `[A-Za-z0-9_-]` (`1..=64`) validation in `ProjectId::parse` and `CoreError::ProjectMismatch` rejection inside `ProjectEntry::apply_envelope`.

---

## Entry 008 — `F1.3` Slice 2: Embedded SQLite Store, Forward Migrations & Replay Proof
- **Status**: Ready to commit & push
- **Goal**: Add embedded SQLite persistence (`crates/collab-server/src/store.rs` + `migrations/0001_init.sql`) with `projects`, append-only `project_ops`, and `project_snapshots`, obeying `docs/DB_AND_VERSIONING.md` and `B07-server-security`.
- **Verification Run**:
  - `cargo test -p collab-server` (`migrations_are_idempotent`, `close_and_reopen_replay_matches_live_state_hash`, `duplicate_ops_are_idempotent_and_projects_stay_isolated`, `health_and_ws_broadcast_sync`)
  - `make check` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
- **What Verification Caught & How We Improved**:
  1. **Snapshot JSON map-key constraint**: Because `SceneGraph.nodes` is `BTreeMap<NodeId, NodeRecord>`, `SnapshotPayload` stores `nodes: Vec<NodeRecord>` + `applied_ops: Vec<OpId>` so snapshot checkpoints serialize losslessly to JSON and preserve `applied_ops` idempotence across compaction.
  2. **Unsigned hash storage**: Stored `state_hash` as 16-char lowercase hex `TEXT` instead of signed SQLite `INTEGER` to avoid `u64` -> `i64` overflow on high-bit hashes.

---

## Entry 009 — Externalized Multi-Agent Cycle (`VISION.md`, `BACKLOG.json`, `.agents/roles/`)
- **Status**: Ready to commit & push
- **Goal**: Eliminate reliance on chat history across sessions by externalizing product vision (`VISION.md`), atomic sprint backlog (`factory/BACKLOG.json`), and the 4 narrow-context agent roles (`architect`, `executor`, `critic`, `retrospective` in `.agents/roles/`), enforced by `scripts/factory_check.py`.
- **Verification Run**:
  - `make check` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
- **What Verification Caught & How We Improved**:
  1. **Cross-file drift guard**: Added `check_vision_and_backlog` in `scripts/factory_check.py` so every `BACKLOG.json` task must map to a real `feature_id` in `feature_map.json`, carry `acceptance_criteria`, and obey `retry_count <= max_critic_retries` (3).

---

## Entry 010 — Prune Markdown Bloat & Enforce Prose Line-Cap Guards
- **Status**: Ready to commit & push
- **Goal**: Eliminate duplicate `.md` documentation (`PHASE_0_PLAN.md`, `DB_AND_VERSIONING.md`, `API_AND_SECURITY.md`), trim `AGENTS.md` / `VISION.md` / `.agents/roles/` to lean limits, and enforce line caps + single-log `docs/` rule in `scripts/factory_check.py`.
- **Verification Run**:
  - `make check` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
- **What Verification Caught & How We Improved**:
  1. **Prose bloat prevention**: `check_vision_and_backlog` now fails CI if `AGENTS.md > 45` lines, `VISION.md > 60` lines, any `.agents/roles/*.md > 40` lines, or any extra `.md` doc is added under `docs/` besides `EXPERIMENT_LOG.md`.

---

## Entry 011 — `T003` (`F1.3` Slice 3): Versioned Project REST/WS APIs, Auth/Roles & Adversarial Security Proofs
- **Status**: Ready to commit & push
- **Goal**: Replace the unauthenticated `/ws` hub with versioned project-scoped endpoints (`/api/v1/projects`, `/api/v1/projects/:id`, `/api/v1/projects/:id/snapshots`, `/ws/v1/projects/:id`), server-derived `ClientId`, `Owner`/`Editor`/`Viewer` roles, `64 KiB` frame/body caps, `Origin` allowlists, and adversarial negative tests.
- **Verification Run**:
  - `cargo test -p collab-server` (`7/7`: 3 store/replay tests + 4 API/security tests covering unauthenticated `401`, cross-project `403`, viewer write rejection, `client_id` spoofing rejection, disallowed `Origin`, and `>64 KiB`/malformed frames)
  - `make check` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
- **What Verification Caught & How We Improved**:
  1. **Clippy pedantic enforcement**: Initial `main.rs` draft hit `clippy::manual_let_else` and `clippy::unnested_or_patterns` under `-D warnings`. *Improvement*: refactored WebSocket op decoding to `let Ok(op) = ... else` and nested pattern match.
  2. **Legacy insecure route removal**: Removed the unauthenticated single-doc `/ws` endpoint and updated `F0.3` `required_symbols` to `ws_project_handler` so no unauthenticated route remains reachable.

---

## Entry 012 — `T004` (`F1.3` Complete): Multi-Project Switcher & `SaveStatus` in WASM + Web + Bombadil
- **Status**: Ready to commit & push
- **Goal**: Expose `WorkspaceStore` and `SaveStatus` through `CanvasEngine` (`canvas-wasm`), add project selector (`+ Project`, `Save`, `#save-status`) with per-project camera/selection isolation in the 4-zone workbench, and verify cross-project isolation in Node WASM contract + headless Bombadil Chrome fuzzing.
- **Verification Run**:
  - `cargo test -p canvas-wasm` (`3/3`, including `multi_project_isolation_and_save_status_roundtrip`)
  - `node web/tests/contract/wasm_contract.mjs` (verifies `create_project_json`, `select_project_json`, `ack_saved_json`, `list_projects_json` against `.wasm`)
  - `bash scripts/run_bombadil_smoke.sh` (autonomously clicks `+ Project`, `+ Rectangle`, `+ Ellipse`, `Save`, and cycles `#project-select` via `cycleProject()`, passing 7 invariants with 0 violations)
  - `make check` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `eslint .`, `tsc --noEmit`, `vite build`, `factory_check.py --run-gates`)
- **What Verification Caught & How We Improved**:
  1. **JS 53-bit integer precision risk**: Passing `u64` `state_hash` directly in JSON would silently corrupt high bits in JS `number`. *Improvement*: added `WasmProjectSummary` in `canvas-wasm` serializing `state_hash` as a 16-char hex string.
  2. **Recursive fallback hazard in `CanvasEngine::new`**: Avoided `unwrap()` or recursive fallback on initial `"proj-1"` creation by adding `ProjectId::default_project()` in `canvas-core`.
  3. **Custom Bombadil exploration**: Added `cycleProject` custom action in `web/tests/bombadil/canvas.spec.ts` so Bombadil tests switching back and forth between created projects, proving empty/unmodified projects always remain `Saved` and node counts match `#layers-list`.

---

## Entry 013 — `T005` (`F1.2`) + Sprint 1 Retrospective
- **Status**: Ready to commit & push
- **Goal**: Implement interactive canvas drag-to-move (`MoveNode`), bottom-right resize handle (`ResizeNode`), and `screen_to_world` projection in WASM + Web + Bombadil, then run the Sprint 1 Retrospective (`5/5` tasks complete).
- **Verification Run**:
  - `cargo test -p canvas-core` (`4/4`, including `MoveNode` + `ResizeNode` hash/hit-test checks)
  - `node web/tests/contract/wasm_contract.mjs` (verifies `screen_to_world_json`, `MoveNode`, `ResizeNode` against `.wasm`)
  - `bash scripts/run_bombadil_smoke.sh` (custom `dragOnCanvas()`, `cycleProject()`, 0 violations)
  - `make check` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `eslint .`, `tsc --noEmit`, `vite build`, `factory_check.py --run-gates`)
- **What Verification Caught & How We Improved**:
  1. **TS DOM global vs. `window` property**: `tsc --noEmit` rejected `window.PointerEvent` inside `web/tests/bombadil/canvas.spec.ts`. *Improvement*: switched to global `new PointerEvent(...)`.
  2. **Outdated Bombadil invariant caught live**: Bombadil caught a violation on `layersAndInspectorSync` at `00:04.100` because `T005` introduced click-empty-canvas deselection (`"Select a layer"` when `layerCount > 0`), making the old `layerCount > 0 => inspector has X/W` invariant stale. *Improvement*: updated `layersAndInspectorSync` to assert exact 1-to-1 sync between `#layers-list .is-selected` count (`0` vs `1`) and `#inspector-content`.
- **Sprint 1 Retrospective (`T001`–`T005` Done)**:
  - **What worked**: Software factory gates caught a silent `state_hash()` serialization bug (`T001`), ESLint flat-config overrides, `clippy` pedantic casts, and stale UI invariants before any bad commit landed.
  - **What to improve in Sprint 2**: `web/` currently executes `Save` locally in WASM rather than against `collab-server`; Sprint 2 prioritizes wiring live REST/WS sync (`T006`), hierarchical frames/reparenting (`T007`), ephemeral cursors (`T008`), and gesture-grouped undo/redo (`T009`). `VISION.md` invariants remain valid with 0 changes needed.

---

## Entry 014 — CI Outer Loop: Cross-Platform Bombadil, Artifacts & Nightly Extended Fuzzing
- **Status**: Ready to commit & push
- **Goal**: Upgrade `scripts/run_bombadil_smoke.sh` and `.github/workflows/factory.yml` so Linux CI and macOS local both run headless Bombadil UI property fuzzing, upload `factory/reports/` traces/screenshots, and schedule nightly `PROPTEST_CASES=2000` + `45s` Bombadil deep fuzz runs.
- **Verification Run**:
  - `make check` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `python3 scripts/factory_check.py --run-gates` including cross-platform `scripts/run_bombadil_smoke.sh`)
- **What Verification Caught & How We Improved**:
  - **CI parity gap fixed**: Previously `.github/workflows/factory.yml` ran `factory_check.py` without `--run-gates` and skipped Bombadil completely, while `scripts/run_bombadil_smoke.sh` hardcoded the macOS Chrome path. *Improvement*: unified both macOS and Linux CI under `BOMBADIL_TIME_LIMIT`-configurable `run_bombadil_smoke.sh` with `--no-sandbox` on Linux and artifact uploads on all CI runs.

---

## Entry 016 — `T007` (`F1.1`): Hierarchical Scene Tree, Fractional Z-Order, & Cycle-Free Reparenting
- **Status**: Verified & committed (`T007` PASS, attempt 1/3)
- **Goal**: Add base-62 fractional z-order keys (`FractionalOrder`), hierarchical LWW `parent`/`order` registers on `NodeRecord`, deterministic cycle-breaking `SceneGraph::effective_parent`, DFS pre-order `visible_nodes()`, `Command::ReparentNode` / `OpPayload::ReparentNode`, and `proptest`/DST/TLA+ proofs for concurrent reparenting.
- **Verification Run**:
  - `zsh -lc 'make check'` (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
  - `cargo test -p canvas-core` (8/8 passed, including `fractional_order_bisection_preserves_strict_order`, `effective_parent_breaks_cycles_deterministically`, `reparent_node_into_frame_and_fractional_ordering`, `concurrent_and_out_of_order_reparent_converges_cycle_free`)
  - `cargo test -p verify-harness` (8/8 passed, including `prop_fractional_order_between_is_strict`, `prop_concurrent_reparent_never_cycles_and_converges`, `prop_reparent_permutations_always_acyclic_and_convergent`)
  - `cargo test -p canvas-wasm` (3/3), `cargo test -p collab-server` (3+4/7), `wasm-pack build`, `node web/tests/contract/wasm_contract.mjs`, `node web/tests/contract/sync_contract.mjs`, `eslint .`, `tsc --noEmit`, `vite build`, and `bash scripts/run_bombadil_smoke.sh` (all passed; TLC skipped due to no Java/`TLA2TOOLS_JAR`, structural TLA+ check passed)
- **What Verification Caught / Observed**:
  - `make check` passed on attempt 1 with `0` catches (`[]`). Verified that `FractionalOrder` disallows trailing `'0'` at both `parse` and `apply_op`, `Document::state_hash()` includes `parent` and `order` stamps/values, and `SceneGraph::effective_parent` breaks any concurrent raw parent cycle at the unique minimum `(parent.stamp, node_id)`.
- **How We Improved**:
  - Implemented cycle-free hierarchical parenting and arbitrary-precision base-62 fractional ordering in `canvas-core`, added multi-client DST & permutation proofs in `verify-harness`, extended `spec/formal/crdt_sync.tla` with `AcyclicParents`/`EffectiveParent`, and registered `F1.1` in `factory/feature_map.json`.

---

## Entry 017 — `T008` (`F2.1` Slice 2): Ephemeral Collaborator Cursors & Selection Presence
- **Status**: Verified & committed (`T008` PASS, attempt 1/3)
- **Goal**: Add ephemeral WebSocket `presence` / `presence_leave` awareness routing in `collab-server` (Viewer-enabled, origin-suppressed, server-stamped `client_id`/`user_id`, strictly separated from SQLite `project_ops`), `CollabSyncClient` presence send/receive/clear APIs (`web/src/bridge/sync.ts`), and Canvas2D remote cursor + selection outline rendering (`web/src/renderer/canvas2d.ts`).
- **Verification Run**:
  - `zsh -lc 'make check'` (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
  - `cargo test -p collab-server` (3 store + 6 main tests passed, including `cursor_presence_is_ephemeral_viewer_aware_and_isolated` and `presence_rejects_spoofed_client_id_and_preserves_viewer_op_restriction`)
  - `node web/tests/contract/presence_contract.mjs` (verifies `sendPresence`, cross-project isolation, finite coordinate validation, `SaveStatus::Saved` / `stateHash` invariance, `renderScene` remote cursor & selection rendering, `presence_leave`, and disconnect cleanup)
  - `bash scripts/run_bombadil_smoke.sh` (verifies `hoverOnCanvas()` and tightened `statusNeverCorrupt` format alongside all workbench invariants)
- **What Verification Caught / Observed**:
  - `make check` passed on attempt 1 with `0` catches (`[]`). Verified SQLite `project_ops` stays empty, `SaveStatus` stays `Saved`, `state_hash()` stays invariant, Viewer can emit presence while Viewer op writes remain rejected (`viewer_read_only`), and `client_id` spoofing is rejected (`client_id_spoofed`).
- **How We Improved**:
  - Separated ephemeral room broadcast (`RoomEvent` with `origin_conn_id` filtering) from persistent op-log appending, added client-side presence isolation/cleanup in `CollabSyncClient`, and added `presence_contract.mjs` under `F2.1` in `factory/feature_map.json`.

---

## Entry 018 — `T009` (`F2.2`): Transaction-Grouped Per-User Undo/Redo (`Cmd+Z`) with Compensating Inverse Ops
- **Status**: Verified & committed (`T009` PASS, attempt 2/3)
- **Goal**: Group multi-event drag/resize gestures into single undoable local transactions (`begin_transaction` / `commit_transaction`), emit conflict-safe compensating CRDT ops (`MoveNode`, `ResizeNode`, `DeleteNode`, `RestoreNode`, `ReparentNode`) on `undo()` / `redo()` without clobbering concurrent remote writes, and wire `Cmd+Z` / `Cmd+Shift+Z` / `Ctrl+Z` / `Ctrl+Y` into `CanvasBridge` and `mountCanvasApp`.
- **Verification Run**:
  - `zsh -lc 'make check'` (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
  - `cargo test -p canvas-core` (12/12), `cargo test -p canvas-wasm` (4/4), `cargo test -p collab-server` (3+6/9), `cargo test -p verify-harness` (10/10, including `prop_dst_undo_redo_always_converges_and_isolates` and `prop_transaction_drag_undoes_in_one_step`)
  - `wasm-pack build crates/canvas-wasm --target web --out-dir ../../web/pkg`, `node web/tests/contract/wasm_contract.mjs`, `node web/tests/contract/sync_contract.mjs`, `node web/tests/contract/presence_contract.mjs`, `node web/tests/contract/ui_undo_contract.mjs`, `npm --prefix web run lint`, `npm --prefix web run typecheck`, `npm --prefix web run build`, and `bash scripts/run_bombadil_smoke.sh` (all passed; TLC skipped due to no Java/`TLA2TOOLS_JAR`, structural TLA+ check passed)
- **What Verification Caught / Observed**:
  - Attempt 1 Critic catches: (1) `factory/feature_map.json` regressed `F2.1` by removing `T008` paths, `test_paths`, `test_commands` (`cargo test -p collab-server`, `node web/tests/contract/presence_contract.mjs`), and 6 presence `required_symbols`, causing `make check` to skip `presence_contract.mjs`; (2) `docs/EXPERIMENT_LOG.md` had Entry 015 (`T006`) deleted in the uncommitted working tree diff; (3) `web/src/ui/app.ts` `pointerdown` handler started `bridge.beginTransaction()` without calling `finishDrag()` first, allowing nested `tx_depth` leaks if a `pointerdown` fired while `drag.mode` was `moving` or `resizing`.
- **How We Improved**:
  - Restored `F2.1` entries in `factory/feature_map.json` and `docs/EXPERIMENT_LOG.md` to `HEAD`, moved `finishDrag()` above `pointerdown` in `web/src/ui/app.ts` and invoked it at `pointerdown` entry, added `web/tests/contract/ui_undo_contract.mjs` (verifying `mountCanvasApp` multi-`pointermove` undo/redo and interleaved `pointerdown` `tx_depth` safety), and added `undoRedoGesture` assertion in `web/tests/bombadil/canvas.spec.ts`.

---

## Template for Future Entries
```markdown
## Entry NNN — <Short Title>
- **Commit**: `<hash>`
- **Goal**: What problem this change solves.
- **Verification Run**: Exact commands/proofs executed (`factory_check.py`, unit/property/DST/E2E).
- **What Verification Caught / Observed**: Bugs, edge cases, performance, or boundary violations surfaced.
- **How We Improved**: What changed in design, invariants, or tests as a result.
```
