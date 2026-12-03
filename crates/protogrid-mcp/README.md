# Protogrid MCP

MCP server over a shared `protogrid_core::Session`: an agent and the UI edit one blueprint live.

- `SharedSession::new(session, wake)` returns the handle (`Clone`, `lock()` for the UI) and a
  `std::sync::mpsc::Receiver<Change>`. Agent edits queue a `Change` (applied outcome, undo, redo)
  and call `wake`; the UI drains the receiver with `try_recv` to highlight what changed.
- `serve_http(shared, addr)` runs inside a tokio runtime and returns an `HttpHandle` (`url()`,
  `token()`, `publish(None)` writes `<data_dir>/protogrid/instance.json`, `shutdown()`). Loopback only,
  bearer token required, endpoint `/mcp`.
- `AgentTools` is the transport-free tool surface: `get_blueprint`, `overview(sheet)` (an ASCII
  map with a generated legend, every facility port and what it links to, direct touches, underground
  pairs and comments), `list_catalog`,
  `search_catalog` (facilities, items and recipes by id or display name), `plan_production(targets, inputs?, recipes?)` (the recipes, machines, items per minute, power and footprint for items at rates; nothing placed), `apply_ops`, `check_ops`, `validate`, `analyze(sheet)` (warnings, net items per minute and layout metrics of one sheet), `route(sheet, from, to, layer?)` (the path a connection would take, not committed), `undo`, `redo`, `get_journal(since)`. Every apply, undo and redo advances a revision; `get_journal` lists the steps after `since`, or the whole journal with `reset: true` once `since` falls out of the last 100 steps. `apply_ops` wraps its
  ops in one `Op::Batch` with `Origin::Agent`, so a call is atomic and one undo step. Ops use the serde
  shape of `protogrid_core::Op`; errors come back as `{"error": {"kind", "message"}}`.

Wiring into the app (done in `protogrid-app`): `State::new` creates the `SharedSession` with a wake
callback that fires the Rune waker (set once in the app's `setup` hook, so the callback never
takes a lock). `setup` also starts `serve_http` on a two-thread tokio runtime the app owns and
publishes the instance file; dropping the state stops both. The `poll` hook drains the receiver
each frame and rebuilds the scene. The UI locks the session for one call at a time and never while
handling a `Change`. Connect with the URL and token from `instance.json` while the app runs.

## Stdio clients

`protogrid-mcp-stdio` relays a stdio MCP client to the running app, for clients that only launch
commands. It reads `instance.json` (URL and token), forwards messages unchanged and never prints
the token. With no app running, or a stale file left by a crashed app (nothing accepts on its port),
it prints `protogrid is not running` to stderr and exits 1; an app that goes away mid-session ends the
shim with a relay error and a non-zero exit.

```sh
cargo build --release -p protogrid-mcp --bin protogrid-mcp-stdio
claude mcp add protogrid -- "$PWD/target/release/protogrid-mcp-stdio"
```

Start the app first (`just run`).
