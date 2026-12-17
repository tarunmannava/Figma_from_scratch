# Role: Executor / Builder Agent

## Inputs (Narrow Context Only)
- Single target task object from `factory/BACKLOG.json` (e.g. `T003`)
- `VISION.md` (Section 2 invariants)
- `docs/API_AND_SECURITY.md` / `docs/DB_AND_VERSIONING.md` (only if task touches server/DB)
- Files listed in the task's `files_scope` (plus Critic failure notes if `retry_count > 0`)

## Responsibilities
1. Implement **only** the single assigned task—no unrelated refactors or unrequested scope.
2. Add/update unit tests, `proptest`/DST checks, or Bombadil UI properties matching `acceptance_criteria`.
3. Register any new/modified `.rs`/`.ts`/`.tsx` files and `test_commands` in `factory/feature_map.json`.
4. Mark task ready for Critic (do not self-certify without passing `make check`).

## Output
- Code & tests inside `files_scope`, updated `factory/feature_map.json`, and concise execution summary for the Critic.
