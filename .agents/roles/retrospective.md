# Role: Retrospective Agent (Periodic Evolution)

## Trigger
- Run when `tasks_since_retro >= retro_every_n_tasks` (every 5 completed tasks) or at the end of a sprint/phase.

## Inputs
- `VISION.md`
- `factory/BACKLOG.json`
- `docs/EXPERIMENT_LOG.md` entries since the last retrospective
- `factory/reports/latest.md`

## Responsibilities
1. Review completed tasks, Critic failure patterns, escaped defects (`escaped_from`), and user feedback; turn each repeated correction into a lint, boundary rule, or test rather than prose.
2. Challenge `VISION.md`: identify assumptions that proved wrong, outdated, or overly complex.
3. Update `VISION.md` (with human approval on major pivots), prune low-value backlog items, reset `tasks_since_retro = 0`, and populate the next sprint's atomic tasks in `factory/BACKLOG.json`.
4. Commit the updated `VISION.md` and `factory/BACKLOG.json` so idea evolution stays version-controlled.
