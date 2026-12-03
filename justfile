# SPDX-License-Identifier: MPL-2.0

set shell := ["bash", "-euo", "pipefail", "-c"]

# List the available commands.
default:
    @just --list

# Run the desktop app unpackaged.
[group('Development')]
run *args='':
    cargo run -p protogrid-app -- {{ args }}

# Regenerate data/catalog.json from the pinned AKEData tables.
[group('Development')]
datagen:
    cargo run -p protogrid-datagen

# Test the MCP tool surface in-process; the server itself starts inside the app.
[group('Development')]
mcp:
    cargo test -p protogrid-mcp

# Build the stdio shim for MCP clients that launch commands; prints the binary path.
[group('Development')]
mcp-stdio:
    cargo build --release -p protogrid-mcp --bin protogrid-mcp-stdio
    @echo "{{ justfile_directory() }}/target/release/protogrid-mcp-stdio"

# Fetch the in-game icons and blueprint pieces into assets/sprites (see assets/sprites/NOTICE.md).
[group('Development')]
sprites:
    cargo run -p protogrid-datagen -- sprites

# Rasterise assets/icon/protogrid.svg into the PNG, ICO and ICNS files the app bundles use.
[group('Development')]
icons:
    #!/usr/bin/env bash
    set -euo pipefail
    cd assets/icon
    magick -background none protogrid.svg -resize 1024x1024 protogrid-1024.png
    for size in 512 256 128 64 32; do
        magick protogrid-1024.png -resize "${size}x${size}" "protogrid-${size}.png"
    done
    magick protogrid-1024.png -define icon:auto-resize=256,128,64,48,32,16 protogrid.ico
    rm -rf protogrid.iconset
    mkdir protogrid.iconset
    for size in 16 32 128 256 512; do
        magick protogrid-1024.png -resize "${size}x${size}" "protogrid.iconset/icon_${size}x${size}.png"
        magick protogrid-1024.png -resize "$((size * 2))x$((size * 2))" "protogrid.iconset/icon_${size}x${size}@2x.png"
    done
    iconutil -c icns protogrid.iconset -o protogrid.icns
    rm -rf protogrid.iconset

# Build the native app bundle and installers for this platform with cargo-packager.
[group('Release')]
package:
    #!/usr/bin/env bash
    set -euo pipefail
    if ! command -v cargo-packager >/dev/null 2>&1; then
        echo "cargo-packager is missing; install it with: cargo install cargo-packager --locked" >&2
        exit 1
    fi
    case "$(uname -s)" in
        Darwin) formats="app,dmg" ;;
        Linux) formats="deb,appimage" ;;
        MINGW* | MSYS* | CYGWIN*) formats="nsis" ;;
        *)
            echo "unsupported host $(uname -s)" >&2
            exit 1
            ;;
    esac
    cargo packager -p protogrid-app --release --formats "$formats"
    echo "Packages are in {{justfile_directory()}}/target/release"

# Measure headless frame times of the canvas.
[group('Development')]
bench:
    cargo bench -p protogrid-app --bench frames

# Check the format, lint and test the workspace.
[group('Checks')]
check:
    cargo fmt --all --check
    just lint
    just test

# Run the tests of the whole workspace. Nextest is used; if not installed, fall back to `cargo test`.
[group('Checks')]
test *args='':
    #!/usr/bin/env sh
    set -eu
    if command -v cargo-nextest >/dev/null 2>&1; then
        cargo nextest run --workspace {{ args }}
    else
        cargo test --workspace {{ args }}
    fi

# Lint the whole workspace with warnings denied.
[group('Checks')]
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Format the workspace with rustfmt.
[group('Checks')]
format:
    cargo fmt
