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

## Entry 015 — `T006` (`F2.1` Slice 1): Web REST/WS Sync Client & Server-Backed `SaveStatus`
- **Status**: Verified & committed (`T006` PASS, attempt 1/3)
- **Goal**: Connect `CanvasBridge` (`web/src/bridge/engine.ts`) to `collab-server`'s `/api/v1/projects` and `/ws/v1/projects/:id` contracts via `CollabSyncClient` (`web/src/bridge/sync.ts`), wire `?server=&token=` sync bootstrap into `web/src/ui/app.ts`, enforce `Saving -> Saved` strictly on server `ack_hash` match (`SaveError` on disconnect), and prove multi-client convergence + cross-project isolation.
- **Verification Run**:
  - `zsh -lc 'make check'` (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
  - `node web/tests/contract/sync_contract.mjs` (bundles `sync_scenarios.ts` against compiled `canvas_wasm`: tests Bearer auth rejection, `/api/v1/projects` CRUD, multi-client `/ws/v1/projects/:id` convergence, `proj-b` isolation, mismatched `ack_hash` prevention of `Saved`, disconnect `SaveError` fallback & reconnect recovery, and `Viewer`/`ClientId` spoofing rejection)
  - `bash scripts/run_bombadil_smoke.sh` (verifies `activeOptionDirtyMarkerMatchesSaveStatus` alongside all existing UI invariants)
- **What Verification Caught / Observed**:
  - `make check` passed on attempt 1 with `0` catches (`[]`). Critic review noted for upcoming `F2.1` server tasks that native browser `WebSocket` cannot send custom `Authorization` headers and `GET /api/v1/projects/:id` currently returns `visible_nodes` rather than op replay history for late joiners.
- **How We Improved**:
  - Added project-scoped `SaveStatus` transitions (`markSaving`, `ackSaved`, `markSaveError`) and `applyProjectEnvelopeJson` in `CanvasBridge`, queued/in-flight op tracking with `64 KiB` frame bounds in `CollabSyncClient`, and registered `F2.1` gates in `factory/feature_map.json`.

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

## Entry 019 — Sprint 2 Retrospective: Multi-View Shell Pivot & UI-Gate Hardening
- **Status**: Verified (`make check` PASS)
- **Goal**: Close the Sprint 2 human checkpoint by replacing the locked single-page 4-zone restriction with a multi-view app shell, and harden factory UI gates so keyboard-only / engine-only slices cannot pass CI again.
- **Verification Run**:
  - `python3 scripts/factory_check.py` (user-facing `ui_selectors`, Bombadil selector coverage, vertical-slice backlog rules)
  - `make check` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
- **What Verification Caught / Observed**:
  1. **Missed Undo/Redo buttons (`T009`)**: Undo/redo shipped as `Cmd+Z` only; live UI review found no visible toolbar controls.
  2. **Single-page multi-project issue (`T004`/`T006`)**: Projects lived in a `<select>` on one workbench page, with no Projects Hub, no open tabs, and no reload persistence.
  3. **Factory UI-gate gap**: `ui_selectors` were optional, Bombadil did not require `offsetWidth > 0`, and Sprint 2 acceptance criteria allowed engine-only / keyboard-only UI features. `F0.2` is a WASM contract feature, so user-facing detection now keys off `web/src`, `web/index.html`, and Bombadil paths.
  4. **Experiment log drift**: Restored missing Entry 015 (`T006`) and removed a duplicated Entry 014 from the working tree.
- **How We Improved**:
  - Updated `VISION.md` Invariant #4 to a `tokens.css` Projects Hub + Multi-Tab Editor shell.
  - Hardened `scripts/factory_check.py`, `factory/feature_map.json`, `.agents/roles/architect.md`, `.agents/roles/critic.md`, and Bombadil visible-control assertions.
  - Planned Sprint 3 (`T010`–`T013`) as vertical UI slices for hub/tabs/persistence, Undo/Redo buttons, Frame + Layers tree, and live collab connect/cursors.

---

## Entry 020 — Experiment Log Sequential & Append-Only Guards
- **Status**: Verified (`make check` PASS)
- **Goal**: Stop experiment-log drift by requiring strictly sequential `## Entry N` headings and refusing deletion of any heading already present in `HEAD`.
- **Verification Run**:
  - `python3 scripts/factory_check.py` (sequential `[1, 2, ..., N]` plus append-only `HEAD:docs/EXPERIMENT_LOG.md` header check)
  - Negative probes: renaming Entry 015 to 099 failed sequential check; deleting Entry 018 failed sequential and append-only checks
- **What Verification Caught / Observed**:
  - Working tree previously had a duplicated Entry 014 and a missing Entry 015 (`T006`). Restored both before enabling the guard.
- **How We Improved**:
  - `scripts/factory_check.py` `check_experiment_log()` now extracts `^## Entry (\d+)\b` headings, rejects gaps/duplicates, and fails if any `HEAD` heading is missing from the working tree.

---

## Entry 021 — `T010` (`F1.3`): Projects Hub, Multi-Tab Editor Shell, and Reload Persistence
- **Status**: Verified (`T010` PASS, attempt 1/3)
- **Goal**: Ship a visible Projects Hub with independent `SaveStatus` badges, node counts, Create/Open/Delete, Multi-Tab Editor navigation, and reload persistence via `localStorage`/`IndexedDB`.
- **Verification Run**:
  - `zsh -lc 'make check'` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `python3 scripts/factory_check.py --run-gates`)
  - `cargo test -p canvas-core` (includes `delete_project_keeps_workspace_non_empty_and_isolated`)
  - `cargo test -p canvas-wasm` (includes `workspace_export_restore_and_delete_roundtrip`)
  - `node web/tests/contract/wasm_contract.mjs`, `bash scripts/run_bombadil_smoke.sh` (Hub <-> Editor `navigateHubEditor`, `offsetWidth > 0`, `latest-hub.png` / `latest-editor.png`)
- **What Verification Caught / Observed**:
  - `make check` passed on attempt 1 with `0` catches. Hub cards render per-project `SaveStatus` and node counts; last-project delete recreates `proj-1`.
- **How We Improved**:
  - Added `delete_project`, `export_workspace_json` / `restore_workspace_json`, `web/src/bridge/persist.ts`, `#projects-hub` / `#project-tabs`, and Bombadil multi-view navigation.

---

## Entry 022 — `T011` (`F2.2`): Visible Undo/Redo Toolbar Buttons
- **Status**: Verified (`T011` PASS, attempt 1/3)
- **Goal**: Close the Sprint 2 miss where undo/redo existed only as `Cmd+Z`. Add visible Undo/Redo toolbar buttons that call the same T009 history path.
- **Verification Run**:
  - `zsh -lc 'make check'`
  - `node web/tests/contract/ui_undo_contract.mjs` (Undo/Redo button clicks revert and restore a grouped drag)
  - `bash scripts/run_bombadil_smoke.sh` (`undoRedoGesture` requires `#btn-undo` / `#btn-redo` `offsetWidth > 0`)
- **What Verification Caught / Observed**:
  - `make check` passed on attempt 1. Buttons disable at undo/redo depth 0 and share `applyUndo` / `applyRedo` with keyboard shortcuts.
- **How We Improved**:
  - Added `#btn-undo` and `#btn-redo` to the editor toolbar, wired them in `web/src/ui/app.ts` / `web/src/main.ts`, and registered both selectors on `F2.2`.

---

## Entry 023 — `T012` (`F1.1`): Visible + Frame Tool and Indented Layers Tree
- **Status**: Verified (`T012` PASS, attempt 2/3)
- **Goal**: Add a visible `+ Frame` toolbar button that creates a Frame, reparents the selected layer into it, and render an indented parent/child Layers tree from `VisibleNode.parent`.
- **Verification Run**:
  - `zsh -lc 'make check'`
  - `bash scripts/run_bombadil_smoke.sh` (`createFrameGesture` requires `#btn-frame` `offsetWidth > 0` and an indented `data-depth > 0` Layers row)
- **What Verification Caught / Observed**:
  - Attempt 1 Critic catch: `web/tests/contract/ui_undo_contract.mjs` mock buttons have no `dataset`, so `renderLayers` threw `Cannot set properties of undefined (setting 'depth')`.
- **How We Improved**:
  - Guarded `dataset` / `style` writes in `renderLayers`, added `#btn-frame`, Frame stroke rendering, `ReparentNode` of the current selection, and registered `F1.1` UI selectors.

---

## Entry 024 — `T013` (`F2.1`): Visible Collab Connect Controls and Remote Cursor Overlays
- **Status**: Verified (`T013` PASS, attempt 1/3)
- **Goal**: Add visible server URL, token, and Connect controls that start `CollabSyncClient` without query params, render remote cursor overlays from `getRemotePresence`, and send local pointer presence.
- **Verification Run**:
  - `zsh -lc 'make check'`
  - `node web/tests/contract/presence_contract.mjs`
  - `bash scripts/run_bombadil_smoke.sh` (`collabConnectProbe` requires connect controls `offsetWidth > 0` and asserts Connect does not change `SaveStatus`)
- **What Verification Caught / Observed**:
  - `make check` passed on attempt 1. `#collab-status` stays separate from `#save-status`; failed or empty Connect leaves `SaveStatus` unchanged.
- **How We Improved**:
  - Wired `#collab-server-url`, `#collab-token`, and `#btn-collab-connect` in `web/src/ui/app.ts`, passed remote presence into `renderScene`, and registered the new `F2.1` UI selectors.

---

## Entry 025 — Editor Toolbar Cleanup: Drop In-Project Create, Group Insert/Collab
- **Status**: Verified (`make check` PASS)
- **Goal**: Remove the redundant `+ Project` button from the open-project editor and move insert tools plus collab fields into dropdowns so the topbar only keeps project-switch and edit actions.
- **Verification Run**:
  - `zsh -lc 'make check'`
  - `bash scripts/run_bombadil_smoke.sh` (Insert/Collab triggers `offsetWidth > 0`; gestures open menus before clicking `#btn-rect` / `#btn-frame` / connect fields)
- **What Verification Caught / Observed**:
  - Attempt 1 factory catch: Bombadil no longer mentioned `#btn-ellipse` or `#collab-status` after those controls moved into closed menus.
- **How We Improved**:
  - Hub `Create` remains the project-create path. Editor uses `#btn-insert` and `#btn-collab` menus. Bombadil opens those menus before asserting inner controls.

---

## Entry 026 — Layers Panel: Kind Marks, Names, and Tree Guides
- **Status**: Verified (`make check` PASS)
- **Goal**: Replace debug layer labels (`Rectangle #1`, `z1`) with a readable tree: kind mark, name, selected state, child guide, and an empty-state line.
- **Verification Run**:
  - `zsh -lc 'make check'`
  - Live editor at `http://127.0.0.1:5174/?view=editor`: layer row reads `Rectangle`, click selects it, inspector shows bounds
- **What Verification Caught / Observed**:
  - `make check` passed on attempt 1. Bombadil still counts `#layers-list li` and `data-depth`.
- **How We Improved**:
  - `renderLayers` drops the z-index suffix, labels a lone shape by kind, and draws Rectangle/Ellipse/Frame marks. Empty list shows `No layers`.

---

## Entry 027 — Drop Redundant Project Dropdown
- **Status**: Verified (`make check` PASS)
- **Goal**: Stop showing both open-project tabs and a project `<select>`. Tabs switch projects. The Projects button only returns to the Hub.
- **Verification Run**:
  - `zsh -lc 'make check'`
- **What Verification Caught / Observed**:
  - `#project-select` was a Sprint 1 leftover. Bombadil `cycleProject` and dirty-marker checks still read it.
- **How We Improved**:
  - Removed the editor `<select>`. `cycleProject` and `projectView` now use `#project-tabs .project-tab`.

---

## Entry 028 — Editor Shows Only the Active Project
- **Status**: Verified (`make check` PASS)
- **Goal**: Stop listing other projects inside an open project. The editor shows the active name and a New action. Switching happens on the Hub.
- **Verification Run**:
  - `zsh -lc 'make check'`
- **What Verification Caught / Observed**:
  - Open-project tabs still offered Project 2 while Project 1 was open. That is a switcher, not a label.
- **How We Improved**:
  - `#project-tabs` renders only the active project. `#btn-new-project` creates and opens that new project alone. Updated `VISION.md` Invariant #4.

---

## Entry 029 — Fresh Screenshots, Reload Proof, and Live Remote Cursor
- **Status**: Verified (`make check` PASS)
- **Goal**: Make the inner-loop UI gates fail closed: screenshots must be produced by the current run, closed Insert/Collab contents must measure as visible, reload must restore layers, and a second client cursor must appear.
- **Verification Run**:
  - `zsh -lc 'make check'`
- **What Verification Caught / Observed**:
  - Screenshot capture used `|| true`, so an old PNG could satisfy the gate.
  - Browser Connect could not send an Authorization header, and the server had no allowlisted CORS.
  - Opening a local-only project after Connect called `loadProject`, got 404, and marked an empty project `SaveError`.
  - The smoke session used client id 10 while the workbench creates ops as client 1, so the server rejected those ops.
  - After Connect, an empty local project could be `UnsavedChanges` when the server hash differed. The offline empty-project rule still requires `Saved` while collab is offline.
- **How We Improved**:
  - `scripts/run_bombadil_smoke.sh` deletes old screenshots, fails if Chrome or the capture fails, and checks the new file mtime.
  - Bombadil temporarily unhides Insert and Collab menus and requires child `offsetWidth > 0`.
  - Bombadil reloads after creating a layer and requires the layer to come back.
  - Smoke starts `collab-server` plus a second presence client. The page connects through the Collab menu, and `#remote-cursors` must show `bob`.
  - WebSocket auth accepts a query token for browsers. CORS echoes only allowlisted origins. Opening a missing remote project creates it on the server. A create conflict loads the existing remote project. While collab is connected, an empty project may be `UnsavedChanges` or `Saving`.

---

## Entry 030 — Sprint 3 Retrospective
- **Status**: Verified (`make check` PASS)
- **Goal**: Close Sprint 3, record what the user rejected, and open a small Sprint 4 from the remaining Phase 2 work.
- **Verification Run**:
  - `zsh -lc 'make check'`
- **What Verification Caught / Observed**:
  - Sprint 3 shipped the hub, visible tools, and collab controls, but the editor project switcher was rejected. Invariant #4 already says other projects are chosen on the Hub.
  - Live collab still assumes the workbench client id matches the smoke session. Reconnect does not yet replay missed ops. Snapshots exist as an API and are not yet a compaction path.
- **How We Improved**:
  - Reset `tasks_since_retro` to 0.
  - Sprint 4 is T014 server-derived `ClientId`, T015 reconnect catch-up, and T016 snapshot compaction.
  - `VISION.md` invariants stay as the user left them.

---

## Entry 031 — Sprint 4 Design Use Case: Text, Fill/Stroke, Screen Frames
- **Status**: Verified after inspector sanitization fix
- **Goal**: Replace the server Sprint 4 with a design sprint so a person can put text, color, and a screen frame on the canvas. Park the old ClientId, reconnect, and snapshot tasks as Sprint 5.
- **Verification Run**:
  - `cargo test -p canvas-core`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `npm --prefix web run lint`
  - `npm --prefix web run typecheck`
- **What Verification Caught / Observed**:
  - Clippy rejected `apply_op`, undo property replay, and workspace restore after the new style registers were added inline.
  - Bombadil typed oversized inspector names and the engine rejected them as `invalid text`, which surfaced as an uncaught exception.
- **How We Improved**:
  - Active sprint is now T014 Text, T015 Fill/Stroke inspector, and T016 Frame as a 1440 by 900 Screen.
  - Previous Sprint 4 work is recorded as Sprint 5 tasks T017–T019.
  - `VISION.md` invariants stay unchanged.

---

## Entry 032 — Screen Composition Gap After the Login Demo
- **Status**: Logged. Plan not implemented.
- **Goal**: Record that Sprint 4 tools do not produce a composable screen, and lock the next steps before more code.
- **Verification Run**:
  - Manual editor check on `http://127.0.0.1:5174/?view=editor`, Project 4.
- **What Verification Caught / Observed**:
  - Layers listed `Login`, `Card`, `Title`, `Subtitle`, `Sign in button`, and `Sign in label`.
  - The canvas read as a blank white screen, a 140×90 card, two same-size text lines, and a blue rectangle. Children were not inside the card.
- **How We Improved**:
  - Do not start Sprint 5 server work next.
  - Next plan edit: phase list in `VISION.md`, then a composition sprint: parent into the selected frame, drag-reparent, editable `X`/`Y`/`W`/`H`, font size, frame children, then stack layout.
  - Implement only after that plan is written and approved. `VISION.md` invariants stay unchanged.

---

## Entry 033 — Pivot Off Server Sprint 5 Onto Screen Composition
- **Status**: Logged. `VISION.md` and `factory/BACKLOG.json` not yet rewritten.
- **Goal**: Record the planning miss and the pivot: what moved, and why.
- **Verification Run**:
  - Manual editor check on `http://127.0.0.1:5174/?view=editor`, Project 4, recorded in Entry 032.
- **What Pivoted**:
  - Next work leaves Sprint 5 server tasks T017 ClientId, T018 reconnect, and T019 snapshot compaction.
  - Next work becomes screen composition: parent new nodes into the selected frame, drag a layer into an existing frame, editable inspector `X`/`Y`/`W`/`H`, text font size, frame children, then stack layout with padding and gaps.
  - Sprint 4 stays done as tool delivery. It is not done as a screen a person can design.
  - `VISION.md` invariants did not change. The phase list is stale: Phase 1 is still marked Active, and Phase 2 still lists server catch-up before composition.
- **Why It Pivoted**:
  - Planning checked that `+ Text`, Fill, Stroke, and a 1440×900 `Screen` exist. It did not check that those pieces can form a screen.
  - The login demo had six layers and still read as a blank frame, a 140×90 card, same-size text, and a blue rectangle. Children were not inside the card.
- **How We Improved**:
  - The miss is now the experiment record, not only a chat note.
  - Backlog and phase-list edits still have to be written. Invariants stay unchanged.

---

## Entry 034 — Screen Composition: Parent, Geometry, Type, Clip, Stack
- **Status**: Verified. `make check` passed.
- **Goal**: Make a screen composable after Sprint 4 only proved that Text, Fill, and Frame controls exist.
- **Verification Run**:
  - `make check`
  - Manual editor check on `http://127.0.0.1:5174/?view=editor`, Project 5.
- **What Verification Caught / Observed**:
  - Bombadil `createFrameGesture` hit `Uncaught command rejected: invalid parent node` when a later Frame insert reused a stale host.
  - `ui_undo_contract.mjs` still looked for `X28Y24W140H90` in inspector text after `X`/`Y`/`W`/`H` became inputs.
  - New Rectangle and Text nodes landed inside the selected Screen and indented in Layers.
  - Inspector `W` changed the card from 140 to 280. Title font size 28 and subtitle font size 14 both rendered.
  - Stack placed Card, then `Welcome back`, then `Sign in to continue` inside the frame with padding 16 and gap 8.
- **How We Improved**:
  - Active sprint is screen composition. Server ClientId, reconnect, and snapshot stay in Sprint 6.
  - `VISION.md` phase list now marks composition as the active phase. Invariants stay unchanged.
  - Frame insert now parents the newly created node, rejected reparents stay caught, and the undo contract reads inspector input values.

---

## Entry 035 — Screen Fidelity After the Northstar Login Reference
- **Status**: Verified. `make check` passed. The reference login still needs a gradient, icons, and an image.
- **Goal**: Record why the login reference cannot be drawn yet, and add the controls that make a two-column rounded screen possible.
- **What Pivoted**:
  - Next work is screen fidelity: corner radius, stroke width, text weight, text alignment, and a horizontal Row.
  - Gradient fills, icons, and images stay later.
- **Why It Pivoted**:
  - The Northstar login is two columns, rounded fields and a button, mixed type weights, and centered button text.
  - Stack, one font size, and sharp rectangles cannot make that screen.
- **Verification Run**:
  - `make check`
  - Manual editor check on `http://127.0.0.1:5174/?view=editor`, Project 7.
- **What Verification Caught / Observed**:
  - Contract mocks have no `arcTo`, so a zero radius still draws with `fillRect` and `strokeRect`.
  - Clicking Row treated padding `0` as missing and wrote padding `16` and gap `8`.
  - Project 7 is a split login: purple left panel, light right form, rounded fields, centered `Sign in` at weight 700, and Screen `Row on`.
- **How We Improved**:
  - Visible Radius, Weight, Align, and Row controls. Row keeps a zero padding. Invariants stay unchanged.
  - Server ClientId, reconnect, and snapshot stay in Sprint 7.

---

## Entry 036 — Canvas Zoom Anchor and Idle Return
- **Status**: Verified. `make check` passed.
- **Goal**: Keep text and geometry under the pointer while zooming, and leave the canvas idle after leaving the grid or the browser tab.
- **Verification Run**:
  - `make check`
  - Manual editor check on `http://127.0.0.1:5174/?view=editor`.
- **What Verification Caught / Observed**:
  - Wheel zoom changed scale without moving the camera, so the point under the cursor slid away from the text and frames.
  - A pointer drag stayed armed after blur, a hidden tab, or a return to the grid with no button down. The grid then panned before the next click.
- **How We Improved**:
  - Zoom keeps the world point under the cursor fixed, and text is clipped to its own box.
  - Leaving the canvas, the window, or the tab ends the gesture. The grid stays idle until the next pointer down.

---

## Entry 037 — Text Tracks Camera Zoom
- **Status**: Verified. `make check` passed.
- **Goal**: Make document text scale with the canvas instead of fighting the zoom.
- **Verification Run**:
  - `make check`
  - `node web/tests/contract/presence_contract.mjs` renders Text + Frame at zoom `2` and `0.5`.
  - Manual editor check at 100%, 120%, and 38%: frame name shrinks/grows with its frame, body copy wraps inside its box.
- **What Verification Caught / Observed**:
  - Frame names used `12 / camera.zoom`, so they stayed 12px on screen while shapes and Text nodes scaled — at 46% the label dwarfed the body copy.
  - Text nodes drew one clipped line, so multi-line copy (599×69 @ 40px, 420×56 @ 16px) truncated instead of wrapping.
- **How We Improved**:
  - Frame names now use world-unit `12px` at `y - 6`, and Text wraps in world units at `fontSize * 1.2` line height. Selection handles and remote-cursor labels stay screen-constant as ephemeral overlay.
  - Next: retrospective is overdue (`tasks_since_retro=8 >= 5`), then Sprint 7 `T017` → `T018` → `T019`.

---

## Entry 038 — Retrospective & Server-Derived ClientId (T017)
- **Status**: Verified. `make check` passed.
- **Goal**: Close Sprint 6, start Sprint 7, and stop clients inventing their own `ClientId`.
- **Verification Run**:
  - `make check`; `node web/tests/contract/sync_contract.mjs`; `cargo test -p canvas-wasm adopt_client_id`.
  - Sync scenarios start Alice/Bob at local id `1` and a third bridge at `99`.
- **What Verification Caught / Observed**:
  - The old spoof scenario expected a `99` bridge on Bob's token to be rejected; with adoption that premise is gone, so it now proves the adopted session reaches `Saved` on a fresh project.
  - Rebuilding the workspace to change identity would rewrite op stamps and `state_hash`; in-place `Document::client_id` adoption preserves both.
- **How We Improved**:
  - Retrospective: Sprint 6 done, Phase 3 active, `tasks_since_retro` reset, T026 text auto-height parked for Sprint 8.
  - `GET /api/v1/session` returns the server identity; `CollabSyncClient.connectProject` adopts it before opening the socket. Alice adopts `10`, Bob `20`, and they converge. Next task is `T018` reconnect catch-up.

---

## Entry 039 — Reconnect Catch-Up (T018)
- **Status**: Verified. `make check` passed.
- **Goal**: A client that disconnects must converge again on reconnect, not just flush its own queued ops.
- **Verification Run**:
  - `make check` (includes Bombadil `collabConnectProbe`: Connect controls `offsetWidth > 0`, SaveStatus uncorrupted).
  - `cargo test -p collab-server`; `node web/tests/contract/sync_contract.mjs` scenario 6b.
- **What Verification Caught / Observed**:
  - `loadProject` ignored the server state except for a hash comparison, and reconnect only reopened the socket — ops broadcast while away were lost forever.
  - Scenario 6b asserts Bob is stale while disconnected, so the test fails without real catch-up.
- **How We Improved**:
  - `ProjectStore::project_ops` returns `(head_seq, ops)`; project detail now carries `ops` + `head_seq`.
  - `connectProject` runs best-effort catch-up after session adoption and before opening the socket; ops apply idempotently, and SaveStatus returns to `Saved` when the hash matches with no local edits pending. `cargo fmt` formatting was caught and fixed by the gate.
  - Note for T019: once compaction deletes pre-snapshot ops, catch-up must also ship snapshot state — the current log is complete only because nothing is deleted yet. Next task is `T019`.

---

## Entry 040 — Snapshot Compaction (T019)
- **Status**: Verified. `make check` passed. Sprint 7 complete.
- **Goal**: Compact a project's op log into a durable snapshot without losing newer ops or changing state.
- **Verification Run**:
  - `make check`; `cargo test -p collab-server` (store + HTTP compaction tests).
  - File-backed close/reopen after compaction replays snapshot + tail to the live `state_hash`.
- **What Verification Caught / Observed**:
  - Snapshots existed but the op log grew forever; nothing pruned it.
  - Clippy's `too_many_lines` rejected piling HTTP compaction asserts into the sync test, so they became a dedicated endpoint test.
  - No migration was needed: the `project_ops` primary key already indexes `(project_id, seq)`, so `0001_init.sql` is unchanged.
- **How We Improved**:
  - `ProjectStore::compact_project` inserts the head snapshot and deletes `seq <= at_seq` in one transaction, returning `(version_id, state_hash, at_seq, pruned_ops)`; ops appended later survive. `POST /api/v1/projects/:id/compact` requires a write role; ordinary snapshots stay non-destructive so T018 catch-up keeps its log.
  - Known seam: after compaction, T018 catch-up only receives tail ops, so a client missing pre-snapshot ops needs snapshot delivery — candidate for the Sprint 7 retrospective / Sprint 8. Human checkpoint: Sprint 7 ends here.

---

## Entry 041 — Sprint 7 Retrospective
- **Status**: Verified. `make check` passed.
- **Goal**: Close Sprint 7, challenge its assumptions, and scope Sprint 8.
- **Verification Run**:
  - `make check`; review of `factory/reports/latest.md` (PASS) and Entries 036–040.
  - Sprint 7 shipped T017, T018, T019 in one commit each with `retry_count: 0` for every task.
- **What Verification Caught / Observed**:
  - Gate catches were small but diagnostic: `cargo fmt` (T018), Clippy `too_many_lines` (T019), and a spoof test whose premise T017 itself invalidated. When an invariant tightens, tests encoding the old assumption break first.
  - Assumptions that proved wrong: clients may choose their own identity; reconnect only needs to flush local ops; a complete op log always exists (compaction broke that one deliberately); stored text state equals rendered text.
- **How We Improved**:
  - No `VISION.md` invariant changes. Phase 3 stays Active until its last seam closes; Phase 4 stays deferred behind correctness and fidelity work.
  - Sprint 8 scoped in order: `T027` snapshot-aware catch-up after compaction, `T026` wrapped text driving node height, `T028` visible zoom-to-fit and 100% controls. `tasks_since_retro` reset to 0.

---

## Entry 042 — Snapshot-Aware Catch-Up (T027, outer loop)
- **Status**: Verified. `make check` passed.
- **Goal**: Keep reconnect catch-up correct after T019 compaction prunes the op log.
- **Verification Run**:
  - `make check`; `node web/tests/contract/sync_contract.mjs` scenario 6c; `cargo test -p canvas-wasm snapshot`.
- **What Verification Caught / Observed**:
  - Op-only catch-up cannot converge for a client that missed pruned ops; visible-node projections cannot fix it either, because `state_hash` covers LWW stamps that projections drop.
- **How We Improved**:
  - Project detail now carries the latest snapshot (full node records + `at_seq`/`state_hash` anchors) via `ProjectStore::latest_snapshot`.
  - WASM gained `export_snapshot_json`/`install_snapshot_json`; the client applies ops first, and only installs the snapshot when that cannot reach the server hash and no local ops are pending (unsent edits are never wiped), then re-applies the tail. Scenario 6c compacts mid-disconnect and Bob still converges to `Saved`.
  - Outer loop continues: next is `T026`.

---

## Entry 043 — Wrapped Text Drives Node Height (T026, outer loop)
- **Status**: Verified. `make check` passed.
- **Goal**: Stop wrapped text overlapping the next stacked sibling.
- **Verification Run**:
  - `make check`; `cargo test -p canvas-core wrapped_text`; `node web/tests/contract/presence_contract.mjs`.
- **What Verification Caught / Observed**:
  - Stack layout advanced by the stored box height while the renderer wrapped text taller than the box. Canvas font metrics vary by platform, so the deterministic core cannot measure real glyphs.
  - Clippy rejected a negated float comparison and a lossy `usize`→`f64` cast in the new core code; both were fixed structurally.
- **How We Improved**:
  - One deterministic measurement model (identical char-width classes + greedy wrap in `scene.rs` and `canvas2d.ts`): core grows stacked/rowed Text bounds to `lines × fontSize × 1.2` before placing siblings, and the renderer breaks lines with the same model, so reserved height always matches drawn text.
  - Outer loop continues: next is `T028`.

---

## Entry 044 — Zoom-to-Fit & 100% Controls (T028, outer loop)
- **Status**: Verified. `make check` passed. Sprint 8 complete.
- **Goal**: Give zoom visible controls instead of wheel-only discovery.
- **Verification Run**:
  - `make check` (Bombadil `zoomControlsGesture` + visible-control list).
  - Live editor: clicking Fit set the readout to 96% for the 1440×900 Screen; clicking 100% restored `100%`.
- **What Verification Caught / Observed**:
  - Zoom was wheel-only with a readout but no controls, so fit/reset were undiscoverable.
- **How We Improved**:
  - Visible `Fit` and `100%` buttons beside `#zoom-readout`: Fit centers the union of all node bounds with a 40px margin (clamped to camera limits, empty canvas resets to 100%), and 100% keeps the viewport centre fixed while restoring zoom 1.
  - Outer loop ends at the Sprint 8 human checkpoint. Phase 3's last seam (T027) is closed, so the next retrospective can mark it Done and scope Phase 4.

---

## Entry 045 — Selected Frame Drags With Its Children (T029 hotfix)
- **Status**: Verified live; `make check` passed.
- **Goal**: Fix the user report that clicking a frame when zoomed in selects a child but never moves the frame.
- **Verification Run**:
  - `npm --prefix web run lint && npm --prefix web run typecheck`; `make check`.
  - Live editor at 246% zoom: with `Screen` selected in Layers, a centre-canvas drag (`buttons: 1`) moved it `20,16 → 61,36` \(((100,50)/2.46 \approx (41,20))\) with selection staying on `Screen`; undo restored `20,16`.
- **What Verification Caught / Observed**:
  - A frame's interior is entirely covered by its children, so hit-testing always grabbed a child; layout-pinned children snap back under `apply_stack_layout`, and free children of a moved frame were left behind because `MoveNode` moves one node.
  - Synthetic drag events need `buttons: 1`: the window `pointermove` handler correctly releases a drag when no button is held.
- **How We Improved**:
  - In `app.ts`, a selected Frame now wins hit-testing inside its own bounds, frames can be grabbed by the title strip above their top edge, and dragging a Frame co-moves its free-layout descendants in the same undo transaction (layout-carried descendants follow via layout translation, so they are excluded to avoid double moves).

---

## Entry 046 — Factory Audit: Proof-Linked Criteria, Scope Gate, Escaped Defects
- **Status**: Verified; `make check` passed.
- **Goal**: The Critic never failed a task (no `critic_failed` in 29 commits), and T026 was marked done with a Bombadil criterion that no test asserts.
- **Verification Run**:
  - `python3 scripts/factory_check.py` plus negative cases: out-of-scope diff on an `in_progress` task, two active tasks, plain-string criterion on an open task, missing proof symbol on `done`, unknown proof file, self-referencing `escaped_from` — each fails; an in-scope diff passes.
- **What Verification Caught / Observed**:
  - `hotfixes` were never validated; `files_scope` was never compared to the diff; T029 fixed a user bug without adding a regression test.
- **How We Improved**:
  - Open tasks need `{"criterion", "proof": "path::test_symbol"}`; `done` proofs must resolve. `in_progress` diffs must stay inside `files_scope`. `escaped_from` counts escaped defects in `latest.md`. Critic is independent and fail-by-default. Queued T030 (escaped from T026) and T031 (T029 regression).

---

## Entry 047 — Shift Budget to Verification: Red/Green Proofs & Real TLC
- **Status**: Verified; `make check` passed with `FACTORY_REQUIRE_TLC=1`.
- **Goal**: Spend more on proving changes than writing them; a passing test that would also pass without the change proves nothing, and `crdt_sync.tla` was only grep-checked (`ts \in Nat` was unbounded, no `.cfg`).
- **Verification Run**:
  - `make prove` on a scratch task: real proof red=fail/green=pass and accepted; vacuous `assert_eq!(1, 1)` proof red=pass and rejected; `done` without a record rejected.
  - TLC: fast model 4.6s, deep model 16M distinct states in 3m33s, no violations. Mutant `EffectiveParent` without cycle-breaking: `AcyclicParents is violated` immediately.
- **What Verification Caught / Observed**:
  - The TLA+ spec could never have been model-checked as written.
- **How We Improved**:
  - `scripts/prove_task.py` reverts implementation files, runs each proof (must fail), restores (must pass), writes `factory/proofs/<id>.json`; `done` requires it. Bounded stamps with `MaxStamp`; `crdt_sync.cfg` runs per change, `crdt_sync.deep.cfg` nightly. CI requires TLC; nightly raises proptest to 20k cases and Bombadil to 5 minutes.

---

## Entry 048 — Harden Proof Runner, Live Bombadil Assertions & Factory Unit Tests
- **Status**: Factory checks, unit tests, TLC, Rust/WASM/Web gates pass; Bombadil smoke gate now fails on 3 newly-live escaped defects queued as `T032`, `T033`, and `T034`.
- **Goal**: Close six Critic defects in `scripts/prove_task.py` and `scripts/factory_check.py`, make Bombadil custom-action `throw new Error(...)` assertions fail runs via `console.error`, and add a committed `unittest` suite for the factory scripts.
- **Verification Run**:
  - `python3 -m py_compile scripts/*.py scripts/tests/*.py`, `python3 -m unittest discover -s scripts/tests` (14 tests in 0.007s), `python3 scripts/factory_check.py` with `FACTORY_REQUIRE_TLC=1`.
  - Injection experiment (`throw new Error("critic-injected failure")` in `composeScreenGesture`): both `run_bombadil_smoke.sh` (exit 2) and `prove_task.run_proof(..., 'RED')` (`fail`) now fail via `noConsoleErrors`.
  - 3 normal `run_bombadil_smoke.sh` runs + focused runs on all gestures: `zoomControlsGesture`, `collabConnectProbe`, `createFrameGesture`, `createTextGesture`, and `fillStrokeGesture` pass; `composeScreenGesture` fails with `Padding control must be visible` (runs 1–2 + focused) and `undoRedoGesture` fails with `Expected Undo button to revert drag` (run 3 + focused).
  - Full `make check` with `FACTORY_REQUIRE_TLC=1`.
- **What Verification Caught / Observed**:
  - Bombadil silently swallowed thrown errors inside `registerCustomAction` handlers, making all 38 `throw new Error(...)` checks in `canvas.spec.ts` no-ops until routed through `console.error`.
  - Making those assertions live exposed 3 real escaped defects: deterministic failures in `composeScreenGesture` (`Padding control must be visible`) and `undoRedoGesture` (`Expected Undo button to revert drag`), plus a state-dependent failure in `createTextGesture` (`Layers must show the new Text node`).
- **How We Improved**:
  - `prove_task.py` substitutes `#[cfg(test)] mod <ident> { ... }` blocks into `HEAD` for same-file Rust proofs, classifies exact `cargo test` matches as `pass`/`fail`/`not_run`/`ambiguous`, runs focused Bombadil specs verified via `bombadil trace --json`, builds once per phase with `finally` artifact rebuild and mode-preserving restore, and writes `file_hashes` only on success.
  - `canvas.spec.ts` routes all 13 custom actions through `checkedAction` (`console.error` on throw), enforced by `factory_check.py`; `factory_check.py` verifies symbol definitions, `task` id, sha256 hashes (including deleted files), duplicate task ids, and active-only proof scope.
  - Added `scripts/tests/test_factory.py` wired into `Makefile`, `.githooks/pre-push`, and CI (`curl -fsSL`); queued `T032`, `T033` (`escaped_from: T009`), and `T034` in `factory/BACKLOG.json`.

---

## Entry 049 — Decision: Spend More on Verification Than on Writing
- **Status**: Human decision (process pivot); implemented in Entries 046–048.
- **Goal**: Record why the factory shifted effort from generating code to proving it.
- **Verification Run**:
  - Audit of the factory against the "slop into gold" talk (Lauren / Potato, Graphbot): deterministic code constraints first, then runtime and formal verification, prose last; most agent tokens go to verification; "if the inner loop produces slop, automating it produces more slop."
- **What Verification Caught / Observed**:
  - Gates were green while quality signals were not: the Critic never failed a task in 29 commits (it graded its own session's work), T026 was marked done with an untested criterion, T029 was found by the human, TLA+ was never model-checked, and 38 Bombadil assertions were no-ops.
  - Cross-model review worked: a second model (Gemini) as Critic found 14 defects in the new tooling; running injected failures, not reading code, exposed the dead Bombadil assertions.
- **How We Improved**:
  - Verification became the gate on `done`: proof-linked criteria, red/green `make prove`, real TLC, live Bombadil checks, factory unit tests, independent Critic (different context, ideally a different model), and `escaped_from` as the quality metric to watch (should trend down while Critic failures become non-zero).

---

## Entry 050 — Stale undoRedoGesture (T033 hotfix, escaped from T029)
- **Status**: Critic PASS (Executor: Gemini; Critic: Claude). `make check` red only on T032 `composeScreenGesture`.
- **Goal**: Triage the newly-live `undoRedoGesture` failure: stale test or product bug.
- **Verification Run**:
  - `make prove TASK=T033`: red=skipped (test-only), green=pass; 3 smoke runs without `undoRedoGesture` violations.
  - Critic mutants in `app.ts`: removing `bridge.undo()` fails with `Expected Undo button to revert drag`; removing `bridge.redo()` fails with `Expected Redo button to reapply drag`; unmutated passes.
- **What Verification Caught / Observed**:
  - Stale test, not an undo bug: synthetic pointer events lacked `buttons`, so T029's `buttons === 0` release aborted the drag, and fixed `(140, 140)` coordinates hit a different rect, comparing two nodes' geometry. The old check passed vacuously whenever the drag did nothing.
- **How We Improved**:
  - Gesture starts a fresh project, drags the created rect's centre with `buttons: 1`, and asserts same node, non-zero move, Undo revert, and Redo reapply. `dragOnCanvas` has the same stale pattern (no assertions depend on it yet).

---

## Entry 051 — Sprint 8 Retrospective
- **Status**: Backlog rescoped; `VISION.md` changes proposed, awaiting human approval.
- **Goal**: Review Sprint 8 (T026–T029) and the verification pivot (Entries 046–050).
- **Verification Run**:
  - Escaped-defect ledger: T030 (from T026), T033 (from T029); origins of T032/T034 unknown. 38 Bombadil assertions were dead until Entry 048.
  - Critic failure pattern: zero failures in 29 commits before the pivot; the factory change itself then failed independent (cross-model) review twice before passing.
- **What Verification Caught / Observed**:
  - Recurring root cause: test gestures drift from product behaviour (synthetic events without `buttons`, hardcoded coordinates) and then pass vacuously.
  - Pruning done tasks would erase the escaped-defect metric, which is computed from the backlog.
- **How We Improved**:
  - Sprint 9 is verification debt before Phase 4: T032, T034 (make the live checks pass for the right reason), T035 (encode the stale-drag lesson as a checker rule plus a Python proof runner), then T030, T031. Done hotfixes with `escaped_from` are kept as the ledger. Phase 4 work and the TLA+ convergence redesign (T036) move to Sprint 10 candidates.

---

## Entry 052 — Stale composeScreenGesture (T032, escaped from T025)
- **Status**: Critic PASS (Executor: Gemini; Critic: Claude). Bombadil smoke still red on T034 and new T037.
- **Goal**: Triage `Padding control must be visible` after `row.click()`.
- **Verification Run**:
  - `make prove TASK=T032`: red=skipped (test-only), green=pass.
  - Critic mutants in `app.ts`: hiding Padding in Row layout fails with `Padding control must be visible`; a no-op Row button fails with `Row layout must activate, got 'Row'`; unmutated passes.
- **What Verification Caught / Observed**:
  - Stale test: `row.click()` rebuilds the inspector (`replaceChildren`), so the Padding element captured before it was detached (`offsetWidth` 0) while the live control was visible. Several `if (el) el.click()` guards also skipped silently.
  - `fillStrokeGesture` passes focused but fails in full runs (`Fill inspector control must be visible`): same silent-skip family, state-dependent. Queued as T037.
- **How We Improved**:
  - Gesture re-queries live elements after every DOM-rebuilding action, turns silent skips into assertions, and asserts Row and Stack actually activate.

---

## Entry 053 — NodeId Collision After Reload Overwrote Nodes (T034, escaped from T017)
- **Status**: Critic PASS on retry 1 (Executor: Gemini; Critic: Claude). `make check` green, including full Bombadil.
- **Goal**: Triage the intermittent `createTextGesture` failure (`Layers must show the new Text node`).
- **Verification Run**:
  - `make prove TASK=T034`, rerun by the Critic: 5 proofs (core unit, verify-harness proptest, two canvas-wasm tests, Bombadil `createAfterReloadGesture`), all red=fail by assertion and green=pass. 5 + 3 full smoke runs with 0 violations.
  - Critic retry 1: create, delete, export, restore, create minted the deleted node's id (`seq 2`).
- **What Verification Caught / Observed**:
  - Real data corruption, not a stale test: `next_seq` advanced only on local mint, so after reload, snapshot install, or ClientId adoption, a new node reused an existing `NodeId` and overwrote it in place. It was masked for months because Bombadil ignored thrown assertions. T037 (`fillStrokeGesture`) had the same cause.
  - Exports kept only visible nodes, so the first fix still reused deleted ids. One user in two tabs shares a ClientId, so concurrent creates can still collide: queued as T038.
- **How We Improved**:
  - `Document` raises `next_seq` past any applied own-client `CreateNode` and rescans before minting; workspace export persists `next_seq` (serde default for old saves); snapshot install keeps the higher mark.

---

## Entry 054 — State-Dependent fillStrokeGesture Preconditions (T037)
- **Status**: Critic PASS on retry 1. `make check` green, including full Bombadil.
- **Goal**: Replace silent skips in `fillStrokeGesture` with explicit visibility/selection preconditions and verify Fill (`#112233`) and Stroke (`#abcdef`) persist on the same selected node.
- **Verification Run**:
  - Retry 0 **FAIL**: unrelated `T039` collab-connect edit was present in `web/src/ui/app.ts`, causing `make prove TASK=T037` to run `red=pass green=pass` instead of `red=skipped`.
  - Retry 1 **PASS**: `make prove TASK=T037` on clean diff (`red=skipped`, `green=pass`); Critic mutation (`SetFill` hardcoded to `#000000` in `web/src/ui/app.ts`) caught with `Expected Fill inspector to show #112233, got '#000000'`; 3 consecutive full `bash scripts/run_bombadil_smoke.sh` runs green; `make check` green.
- **What Verification Caught / Observed**:
  - Stale-element and silent-skip guards previously masked failures when Fill/Stroke controls were missing or detached after DOM rebuilds.
  - Unrelated in-flight edits inside a task's `files_scope` break test-only proof classification in `prove_task.py`; `T039` stays queued separately in `hotfixes`.
- **How We Improved**:
  - `fillStrokeGesture` now asserts editor visibility, visible `+ Rectangle`, layer count increment, newly selected node id, live re-queried inspector inputs across both `change` events, and exact `#112233` / `#abcdef` values on the same node.

---

## Entry 055 — Prevent Redundant Connect from Disposing Active Sync (T039, escaped from T013)
- **Status**: Critic PASS on retry 1. `make check` green, including full Bombadil.
- **Goal**: Stop clicking **Connect** for the same server URL and token while connected, connecting, or `Saving` from tearing down `CollabSyncClient` and flipping `SaveStatus` to `SaveError`.
- **Verification Run**:
  - `make prove TASK=T039`: `web/tests/bombadil/canvas.spec.ts::collabConnectProbe` (`red=fail` with `Connect must not corrupt SaveStatus ('Saving' -> 'SaveError')`, `green=pass`).
  - `make check` green.
- **What Verification Caught / Observed**:
  - Critic retry 0 **FAIL**: URL comparison in `web/src/ui/app.ts` lacked trailing-slash normalization matching `CollabSyncClient::normalizeBaseUrl`, and `collabConnectProbe` silently skipped its regression assertions if `collab-server` was unreachable (`if (connected)`).
- **How We Improved**:
  - Normalized `syncUrl` and input URL via `normalizeCollabUrl` (`raw.trim().replace(/\/+$/, "")`) before guarding redundant Connect clicks while `connected`, `connecting`, or `Saving`, while preserving reconnect on URL/token changes.
  - Hardened `collabConnectProbe` to fail when not connected or `#btn-save` is missing, test a trailing-slash URL, and assert both `save-status` stability and `collab-status === "connected"`.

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
