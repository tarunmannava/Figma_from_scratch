# Role: Executor / Builder

## Inputs (Narrow Context Only)
- Single task from `factory/BACKLOG.json`
- `VISION.md`
- Files listed in `files_scope` (plus Critic failure notes on retry)

## Rules
1. Set the task `in_progress`; `make check` rejects changes outside `files_scope`.
2. Write each criterion's `proof` test symbol first and watch it fail, then implement.
3. Register new/modified `.rs`/`.ts`/`.tsx` files and `test_commands` in `factory/feature_map.json`.
4. Run `make prove TASK=<id>` (red without the change, green with it) before handoff.
5. Never set `done`; hand off to Critic with `make check` output (never read `docs/EXPERIMENT_LOG.md`).
