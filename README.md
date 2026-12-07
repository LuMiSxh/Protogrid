<div align="center">

<img src="assets/icon/protogrid-1024.png" width="112" height="112" alt="Protogrid app icon" />

# Protogrid

**Design, simulate and share Arknights: Endfield factories with another person and an agent on one live blueprint.** Protogrid is a free native Rust desktop app built on Rune.

[![Version](https://img.shields.io/badge/version-0.1.0-477acc?style=flat-square&labelColor=23252a)](#)
[![Rust 1.100](https://img.shields.io/badge/rust-1.100-477acc?style=flat-square&labelColor=23252a)](rust-toolchain.toml)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-477acc?style=flat-square&labelColor=23252a)](#packages)
[![MPL-2.0 license](https://img.shields.io/badge/license-MPL--2.0-477acc?style=flat-square&labelColor=23252a)](LICENSE)

**[Releases](https://github.com/LuMiSxh/Protogrid/releases)** · **[Play in the browser](https://lumisxh.github.io/Protogrid/)** · [Issues](https://github.com/LuMiSxh/Protogrid/issues) · [Source](https://github.com/LuMiSxh/Protogrid)

</div>

## Get started

1. Download the package for your platform from the [latest release](https://github.com/LuMiSxh/Protogrid/releases/latest): a `.dmg` on macOS, the setup `.exe` on Windows, or `.deb`/`.AppImage` on Linux. Drag the app into Applications or install the package.
2. Open Protogrid. The macOS build is not notarized, so right-click the app and choose **Open** the first time; Windows SmartScreen needs **More info → Run anyway**.
3. Choose a sheet and start placing machines, or open a blueprint saved to disk. The palette, planner and simulation are all in the one window.

> [!NOTE]
> Protogrid is an unofficial community project. It is not affiliated with Gryphline, Hypergryph, Yostar, or Bilibili. The game images under `assets/sprites/` belong to their respective owners and are not MPL-2.0; see [`assets/sprites/NOTICE.md`](assets/sprites/NOTICE.md).

## Features

- Model a factory floor on layered grids: facilities, belts, pipes, bridges, splitters, convergers, control ports, underground links and comments.
- Plan production from a target item, with recipe choice, byproducts, power draw and footprint totals.
- Simulate the blueprint tick by tick with discrete items, machine buffers, starved/clogged states, gas environments and control-port limits.
- Set what every source delivers: the Spawner, Depot Unloaders, mining rigs and pumps, plus primed machine starts.
- Share one versioned Protogrid code that carries the whole blueprint, including Spawners, source rates, primed starts, settings and notes. Codes only open in Protogrid.
- Export the sheet as a PNG with an optional statistics column: what it needs and makes per minute, the per-hour totals, power draw and footprint.
- Co-design live over MCP: the app hosts a loopback server and ships a stdio shim, so an agent edits the same undoable session you do.
- Run the editor in a browser too, with the tab's autosave and share-code round trips, built by the `Pages` workflow.
- Package native bundles for macOS, Windows and Linux from one GitHub workflow.

## MCP

The running app writes its endpoint and bearer token to the platform config directory (`~/Library/Application Support/protogrid/instance.json` on macOS). The packaged bundle contains both `protogrid` and `protogrid-mcp-stdio`.

Point a stdio MCP client at the shim inside the bundle:

```json
{
    "mcpServers": {
        "protogrid": {
            "command": "/Applications/Protogrid.app/Contents/MacOS/protogrid-mcp-stdio"
        }
    }
}
```

On Windows the shim sits next to `protogrid.exe`; on Linux it is installed beside the app binary. `just mcp` tests the tool surface in-process.

## Browser

Rune's experimental web target builds the same editor for the browser. The `Pages` workflow publishes it to GitHub Pages on every push to `main`; enable **Settings → Pages → Source: GitHub Actions** in the repository once.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked   # the version in Cargo.lock
just web            # builds target/web through Rune's web-build.sh
just web-serve      # http://localhost:8000
```

The tab keeps the blueprint in `localStorage`, so a refresh restores it. It has no filesystem and no MCP server: use Share/Import codes to move a blueprint between the browser and the desktop app, and the Save shortcut downloads the blueprint as JSON. Export PNG is available in both builds and downloads the image in the browser.

## Packages

`just package` builds the native bundle and installers for the current platform with [`cargo-packager`](https://github.com/crabnebula-dev/cargo-packager): `.app` and `.dmg` on macOS, an NSIS installer on Windows, `.deb` and `.AppImage` on Linux.

```sh
cargo install cargo-packager --locked
just package
```

The artifacts land in `target/release`. The `Package` GitHub workflow builds all three platforms on a `v*` tag and attaches the results to the release.

## Development

You need Rust 1.100 and [`just`](https://github.com/casey/just).

```sh
git clone https://github.com/LuMiSxh/Protogrid.git
cd protogrid
just check
```

| Command            | Purpose                                                       |
| ------------------ | ------------------------------------------------------------- |
| `just check`       | Run rustfmt, clippy with warnings denied, and the test suite  |
| `just run`         | Build and open the desktop app                                |
| `just web`         | Build the browser app into `target/web`                       |
| `just web-serve`   | Serve the last browser build on `localhost:8000`              |
| `just web-check`   | Check the app for the `wasm32-unknown-unknown` target          |
| `just test [ARGS]` | Run the tests, through nextest when it is installed           |
| `just mcp`         | Test the MCP tool surface in-process                          |
| `just datagen`     | Regenerate `data/catalog.json` from the pinned AKEData tables |
| `just sprites`     | Regenerate the game icons and blueprint pieces                |
| `just icons`       | Build the Icon Composer source into the bundle icons          |
| `just package`     | Build the app bundle and installers for this platform         |

`just icons` needs macOS 26, Xcode 26 and Icon Composer; the generated icon files are committed, so a normal build does not need them. `just package` additionally needs `cargo-packager`.

Run `just --list` for every command.

## Support

Open an [issue](https://github.com/LuMiSxh/Protogrid/issues) for bugs, blueprint problems or feature requests. Include the platform, the Protogrid version shown in the share dialog or release, and the steps that reproduce the problem.

## License

Protogrid is licensed under the [Mozilla Public License 2.0](LICENSE).

Copyright © 2026 LuMiSxh. Arknights and its artwork belong to their respective owners.
