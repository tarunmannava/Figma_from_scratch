# Repository Instructions (`AGENTS.md`)

1. **Read Persistent State First**: Check `VISION.md` and `factory/BACKLOG.json` before asking the user for context.
2. **Enforced by Code, Not Prose**: Architecture boundaries, formatting, Rust safety, TS/ESLint rules, DB/API checks, and orphan-file detection are enforced by `Cargo.toml`, `factory/boundaries.json`, `web/eslint.config.mjs`, and `scripts/factory_check.py`. Fix root causes when checks fail.
3. **4-Agent Cycle (`.agents/roles/`)**:
   - **Architect** (`architect.md`): Keeps `factory/BACKLOG.json` scoped to the active sprint.
   - **Executor** (`executor.md`): Pulls **one** `todo`/`critic_failed` task using only `VISION.md` + that task's `files_scope`.
   - **Critic** (`critic.md`): Evaluates `make check` + `acceptance_criteria` + negative tests (`max_critic_retries = 3`).
   - **Retrospective** (`retrospective.md`): Runs when `tasks_since_retro >= retro_every_n_tasks` to update `VISION.md` & `BACKLOG.json`.
4. **Verification Gate**: Every change must pass `make check` (includes `cargo fmt --check`, `cargo clippy -- -D warnings`, Rust unit/`proptest`/DST/DB/WASM tests, `eslint`, `tsc`, `vite build`, Bombadil UI checks, and `scripts/factory_check.py --run-gates`) and append 1 concise entry to `docs/EXPERIMENT_LOG.md`.
5. **Human Checkpoints**: Stop for user approval at sprint/phase ends, after 3 Critic failures, or before changing `VISION.md` invariants.
