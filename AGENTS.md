# Agent Instructions

## Project

- Protogrid is a native factory/blueprint designer for Arknights: Endfield, aiming at gameheads.gg feature parity, with an MCP server so an agent and the user co-design one blueprint live.
- Parity comes first and UI polish comes last.

## Workspace

- `crates/protogrid-core`: blueprint model, ops (undo/redo), validation, routing, logistics roles, power, calculator, analysis, Protogrid share codec, catalog.
- `crates/protogrid-mcp`: MCP tools over the shared session, streamable HTTP server started by the app, stdio shim (`protogrid-mcp-stdio`).
- `crates/protogrid-app`: the Rune desktop app; a toolkit-free gesture state machine (`editor/`) and a thin Rune shell (`app.rs`).
- `crates/protogrid-datagen`: builds `data/catalog.json` from the AKEData tables pinned in `data/akedata.lock.json`, and with `sprites` the game icons and blueprint pieces in `assets/sprites/`.

## Commands

| Task                             | Command                                                                                          |
| -------------------------------- | ------------------------------------------------------------------------------------------------ |
| Full check (fmt, clippy, tests)  | `just check`                                                                                     |
| Tests, lint, format              | `just test [ARGS]`, `just lint`, `just format`                                                   |
| One crate                        | `cargo nextest run -p protogrid-<crate>`, `cargo clippy -p protogrid-<crate> --all-targets -- -D warnings` |
| MCP tool surface                 | `just mcp`                                                                                       |
| Desktop app                      | `just run`                                                                                       |
| MCP stdio shim                   | `just mcp-stdio` (prints the binary path)                                                        |
| Regenerate catalog               | `just datagen`                                                                                   |
| Regenerate sprites               | `just sprites`                                                                                   |
| Regenerate app icon              | `just icons` (needs ImageMagick, Icon Composer and Xcode 26 `actool`)                            |
| Package native app and installers | `just package` (`cargo-packager`)                                                               |
| Frame bench                      | `just bench`                                                                                     |

## External References

| Need                                                         | File                                                          |
| ------------------------------------------------------------ | ------------------------------------------------------------- |
| Game rules (bridges, splitters, underground, power, filters) | `../aefo/docs/game-rules.md`                                  |
| Rune views and headless tooling                              | `~/.cargo/git/checkouts/rune-*/46ec775/crates/rune/README.md` |

## Conventions

- Rust 1.100, edition 2024. Tabs and a 110-column limit come from `rustfmt.toml`.
- Rust source starts with `// SPDX-License-Identifier: MPL-2.0`, and just files with `#`. Markdown, JSON and TOML get none.
- Shared dependencies are in `[workspace.dependencies]` and lints in `[workspace.lints]`. `unsafe_code` and `todo!` are denied, and `unwrap` warns, so return errors with `?` instead.
- Commit messages are short imperative sentences ("Link underground manifolds as a whole"); branches are `<type>/<outcome>`.
- `assets/sprites/` holds game images that are not MPL-2.0 (see `assets/sprites/NOTICE.md`); `just sprites` regenerates them, never hand-edit.
- `data/catalog.json` is generated: change `protogrid-datagen` and run `just datagen`; never hand-edit it. It is compiled in with `include_str!`, so a regenerated file has to be committed.
- `CLAUDE.md` is a symlink to this file; edit `AGENTS.md` only.

## Architecture rules

- Every blueprint change is a core op (`protogrid-core/src/op.rs`) applied through the session: that gives undo/redo shared between the user and the agent, plus live redraw.
- New user-facing functionality goes into core first, then is exposed both in the app and as MCP tools (`protogrid-mcp/src/tools.rs`). A new tool is an entry in `specs()`, an arm in `call()`, and a test in `crates/protogrid-mcp/tests/tools.rs`.
- New model data must round-trip the Protogrid share codec (`codec.rs`) and the save format (`protogrid-app/src/persist/`).
- `protogrid-core` and `protogrid-mcp` stay free of Rune and UI dependencies.
- `SharedSession::lock` covers one synchronous session call and is never held across an `.await`; do not copy the inner `Session` or take a second lock inside a tool.
- Game facts come from AKEData via datagen, or from aefo's `game-rules.md`; record an unverified assumption beside the code or data it affects.
- Solid/fluid duplicates (e.g. `refining_unit` / `refining_unit_solid`) are one facility, and the recipe picks the variant.

## Code style

- Readability comes before performance: take the less obvious or faster form only when `just bench` or a test shows the simple one is too slow, and say what was measured.
- Split a file past ~1000 lines, or sooner when it holds two concepts, into `foo/mod.rs` plus `foo/` (as `editor/mod.rs` with `editor/{draw,pair,comment}.rs`). Tests split by topic the same way; existing oversized files can wait until they are next touched.
- Comments explain a why or a constraint in a line or two: `///` on modules and public items, `//` only where the code cannot say it itself. No commented-out code, changelog notes or section banners.

## Tests

- Unit tests live in `src/<module>/tests.rs` behind `#[cfg(test)] mod tests;`, integration tests in `crates/<crate>/tests/<topic>.rs`, or `tests/<topic>/mod.rs` when split, and shared fixtures in `tests/support/mod.rs`. No `mod tests { .. }` block inside the module it tests.
- One behaviour per test, through a public interface, with an exact expected value. No getters, derives, third-party behaviour or "the mock was called"; merge duplicates; delete a test that stays green when the behaviour breaks, and see a new test fail before the fix.

## Writing Rune code

- Views are Elm-style: `fn view(&S, &mut Cx<S>) -> El`. Handlers mutate state, and the view re-runs.
- Gesture logic stays in `editor/` as plain state plus events; the Rune shell only translates input and draws `scene/` output.
- Put a stable `.key(..)` on every stateful or focusable element: the interaction tests find elements by key.
- No blocking work or `std::fs` in `view` or handlers.
- Bump the Rune rev in `rune` and every `[patch.crates-io]` entry together.

## Gotchas

- Only macOS runs locally, and keymap tests bound to Cmd fail on Linux.
- 1 tile = 1 m is assumed for the underground length limit (300 m).
- On macOS, app state lives in `~/Library/Application Support/protogrid/`: `settings.toml`, `autosave.json`, `recent.txt`, and `instance.json` with the MCP bearer token. Keep the token out of logs, commits and issues. Tests pass `State::new(None)` or a temp dir.
