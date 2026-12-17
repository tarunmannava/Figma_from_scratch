# API & Security Contract

Governs all Rust (`canvas-core`, `canvas-wasm`, `collab-server`) and TypeScript (`web/src/bridge/`) boundaries.

## 1. API Design Rules
1. **Single Contract (`Rust <-> TS`)**: `web/src/bridge/protocol.ts` shapes must pass the compiled WASM contract test (`web/tests/contract/wasm_contract.ts`) on every build.
2. **Project-Scoped & Versioned Endpoints**: Server endpoints and WebSocket frames explicitly carry protocol version and `project_id` (`/api/v1/projects`, `/api/v1/projects/:id`, `/ws/v1/projects/:id`).
3. **Structured Errors**: HTTP, WS, and WASM boundaries return typed error codes (`{ code, message }`)—never panics or internal traces.
4. **Commands In, Snapshots Out**: Callers submit typed `Command`s and read immutable snapshots (`VisibleNode[]`, `ProjectSummary`); no direct node mutation setters.
5. **Idempotent Mutations**: Every mutating op carries a unique `OpId`; retries are safe no-ops (`applied_ops` + DB `UNIQUE` constraint).

## 2. Call Security Rules & Adversarial Verification
1. **Server-Derived Identity**: Derive `UserId` and `ClientId` from the verified auth/session token at HTTP/WS upgrade; reject any `Op` whose `op.id.client` mismatches the authenticated connection.
2. **Per-Project Role Authorization**: Enforce `Owner` / `Editor` / `Viewer` per `project_id` on every REST and WS call (`Viewer` cannot submit `Op`s).
3. **Bounded Payloads & Rate Limits**: Enforce WebSocket max frame size (`64 KiB`), body limits, and finite geometry checks before acquiring room locks.
4. **Origin / CORS / Log Hygiene**: Restrict CORS/`Origin` to explicit allowlists (never permissive `*` with credentials) and never log tokens, cookies, or secrets.
5. **Mandatory Adversarial Tests**: Every new endpoint or WS handler ships with negative tests proving unauthenticated, cross-project, viewer-write, client-spoofing, and oversized/malformed requests are rejected cleanly without mutating `state_hash()`.
