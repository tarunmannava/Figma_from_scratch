# Software Factory Instructions (`AGENTS.md`)

Every change in this repository must follow the **one-change-at-a-time, verified** workflow.

## 1. Architecture & Boundary Rules
- **Pure Brain (`crates/canvas-core`)**: Deterministic Rust only. No wall-clock time, no `HashMap`/`HashSet`, no network/I/O, no `unsafe`, no `unwrap()`/`expect()`/`panic!()`.
- **Thin Adapters**: `crates/canvas-wasm` and `crates/collab-server` delegate all document invariants to `canvas-core`.
- **Multi-Project Invariant (`F1.3`)**: Never treat the app as a single global document. Every project has its own `ProjectId`, isolated state/room, and independent saved status (`Saved` / `UnsavedChanges` / `Saving` / `SaveError`).
- **API & Security Contract**: Follow `docs/API_AND_SECURITY.md`—project-scoped versioned routes, server-derived `ClientId`, per-project role checks, bounded frames, structured errors, and adversarial negative tests on every endpoint/WS change.
- **UI Isolation (`web/`)**:
  - `web/src/renderer/` is read-only and must never import `bridge/engine` or networking APIs.
  - All mutations go through typed `Command`s via `web/src/bridge/`.
  - Lock design tokens (`tokens.css`) and fixed workbench layout before writing UI components; keep UI views pure projections of engine state.

## 2. Verification Rules at Every Point of Change
Never write throwaway, hardcoded Playwright click-scripts from scratch for UI testing. Use **property-based verification** at every layer:

1. **Core / Server Changes (`crates/`)**:
   - Add unit tests in `crates/canvas-core` for deterministic behavior.
   - Add `proptest` invariants and seeded DST checks in `crates/verify-harness` for any new operation, CRDT rule, or project-isolation behavior.
   - Run:
     ```sh
     cargo fmt --all -- --check
     cargo clippy --workspace --all-targets -- -D warnings
     cargo test --workspace
     ```
2. **WASM / Web / UI Changes (`web/`)**:
   - Add or extend **Bombadil property invariants** in `web/tests/bombadil/` (`extract`, `always`, `eventually`, plus `@antithesishq/bombadil/browser/defaults`) covering the new UI capability (e.g., no errors, no cross-project leakage, valid layout/state sync).
   - Run TypeScript & build checks:
     ```sh
     npm --prefix web run typecheck
     npm --prefix web run build
     ```
   - Run Bombadil against the local app (`vite` preview/dev):
     ```sh
     npx bombadil browser test --headless --exit-on-violation --time-limit 15s http://127.0.0.1:5173 web/tests/bombadil/canvas.spec.ts
     ```
3. **Factory & Experiment Tracking**:
   - Register every new or modified `.rs`/`.ts`/`.tsx` source and test file under its feature's `paths` / `test_paths` in `factory/feature_map.json`, along with the exact `test_commands` that verify it (`scripts/factory_check.py` fails on any unmapped file or missing `test_commands`).
   - Run `python3 scripts/factory_check.py --run-gates`.
   - Record what verification caught and what improved in `docs/EXPERIMENT_LOG.md` before committing.

## 3. Multi-Agent Cycle & Persistent State
- **Never rely on chat memory**: Read `VISION.md` and `factory/BACKLOG.json` at session start.
- **Role separation** (`.agents/roles/`):
  1. **Architect** (`architect.md`) keeps `factory/BACKLOG.json` populated for the active sprint only.
  2. **Executor** (`executor.md`) pulls **one** `todo`/`critic_failed` task with narrow `files_scope`.
  3. **Critic** (`critic.md`) verifies `make check` + `acceptance_criteria` + negative tests (max **3 retries** before escalating to human).
  4. **Retrospective** (`retrospective.md`) runs when `tasks_since_retro >= retro_every_n_tasks` (or at sprint end) to challenge and version-control `VISION.md` and `factory/BACKLOG.json`.
- **Human Checkpoints**: Pause for approval at sprint/phase ends, after 3 Critic failures, or before modifying `VISION.md` core invariants.
