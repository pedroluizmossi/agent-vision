# AGENTS.md

## UI SDK (`app/`)

Before using ui-sdk, follow the ui-sdk skill if it's installed, and read
`app/node_modules/@ui-sdk/react/docs/llms.txt`.

To build a new component, also search `app/node_modules/@ui-sdk/react/docs/core.md` by heading,
and read `rendering.md` next to it.

## Storage

- **Daemon (source of truth):** SQLite via `rusqlite` (bundled, WAL) in `crates/core/src/store.rs`.
  Default path `dirs::data_dir()/agent-vision/agent-vision.db`; override with `AV_DB`.
  - `tasks(id, status, created_at, data)`: `data` is the whole `Task` as JSON; extra columns only
    for indexing/sorting.
  - `events(task_id, seq, data)`: append-only per-task event log (`TaskEvent` as JSON), read
    incrementally with `events(task_id, after)`.
  - `projects(id, path UNIQUE, data)`: directories the user added. The desktop app only reads
    local Claude Code/Codex sessions inside them (`app/src-tauri/src/sessions.rs`).
  - Tests use `Store::in_memory()`.
- **App (`app/`):** `localStorage` only for local UI preferences (`av.*` keys), via
  `app/src/lib/user-settings.ts` and `app/src/hooks/use-persistent-state.ts`. Never store tasks or
  history there; they come from the daemon API.
