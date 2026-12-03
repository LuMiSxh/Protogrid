# Protogrid datagen

Host-only tool that builds `data/catalog.json` (the `protogrid-core::catalog` module) from pinned AKEData
TableCfg tables. Regenerate with:

```sh
cargo run -p protogrid-datagen
```

- `data/akedata.lock.json` pins the full AKEData version id and the SHA-256 of every table used.
  Tables are cached under `.cache/akedata/<version>/TableCfg/` (gitignored); the network is touched
  only when a table is missing, and a hash that differs from the lock is an error.
- To move to another game version, set `version` in the lock, empty `tables`, and rerun.
- English names come from `I18nTextTable_EN`. Pieces without an English name are unreleased and skipped.
- Items and recipes come from `FactoryItemTable`, `ItemTable` and `FactoryMachineCraftTable`. A recipe is kept only when every item in it is released.
- Port mapping rules and the table list are documented in `src/convert.rs` and `src/table.rs`.
- `cargo run -p protogrid-datagen -- sprites` writes every image as lossless WebP and generates the belt and pipe tiles itself (`src/conduit_tile.rs`); the game only supplies the building pieces and icons.
- AKEData is a third-party mirror with no published terms; check before redistributing the output.
