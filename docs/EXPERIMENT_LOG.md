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

## Template for Future Entries
```markdown
## Entry NNN — <Short Title>
- **Commit**: `<hash>`
- **Goal**: What problem this change solves.
- **Verification Run**: Exact commands/proofs executed (`factory_check.py`, unit/property/DST/E2E).
- **What Verification Caught / Observed**: Bugs, edge cases, performance, or boundary violations surfaced.
- **How We Improved**: What changed in design, invariants, or tests as a result.
```
