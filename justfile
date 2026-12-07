# SPDX-License-Identifier: MPL-2.0

set shell := ["bash", "-euo", "pipefail", "-c"]

# List the available commands.
default:
    @just --list

# Run the desktop app unpackaged.
[group('Development')]
run *args='':
    cargo run -p protogrid-app -- {{ args }}

# Build the browser app into target/web; needs the wasm target and the pinned wasm-bindgen CLI.
[group('Development')]
web *args='':
    #!/usr/bin/env bash
    set -euo pipefail
    rev=$(sed -n 's/.*rev = "\([0-9a-f]*\)".*/\1/p' Cargo.toml | head -1)
    short=${rev:0:7}
    script=$(ls -d "$HOME"/.cargo/git/checkouts/rune-*/"$short"*/scripts/web-build.sh 2>/dev/null | head -1)
    if [ -z "$script" ]; then
        clone="${RUNES_DIR:-target/rune}"
        if [ ! -d "$clone/.git" ]; then
            git clone --filter=blob:none https://github.com/anomalyco/rune "$clone"
        fi
        git -C "$clone" fetch --depth 1 origin "$rev"
        git -C "$clone" checkout --detach FETCH_HEAD
        script="$PWD/$clone/scripts/web-build.sh"
    fi
    mkdir -p target/web
    cp web/index.html target/web/index.html
    "$script" protogrid-app --out target/web {{ args }}

# Serve the last browser build at http://localhost:8000.
[group('Development')]
web-serve:
    python3 -m http.server 8000 -d target/web

# Check the browser app without producing a wasm bundle.
[group('Development')]
web-check:
    cargo check -p protogrid-app --target wasm32-unknown-unknown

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

# Build the Icon Composer source into the PNG, ICO and native macOS icon files.
[group('Development')]
icons:
    #!/usr/bin/env bash
    set -euo pipefail
    cd assets/icon
    here="$PWD"
    ictool="/Applications/Icon Composer.app/Contents/Executables/ictool"
    if ! command -v xcrun >/dev/null 2>&1 || [ ! -x "$ictool" ]; then
        echo "icon generation needs Xcode 26 and Icon Composer" >&2
        exit 1
    fi
    magick -background none protogrid.svg -resize 1024x1024 protogrid.icon/Assets/art.png
    rm -rf .icon-build
    mkdir .icon-build
    "$ictool" "$here/protogrid.icon" --export-image --output-file "$here/.icon-build/rendered.png" \
        --platform macOS --rendition Default --width 1024 --height 1024 --scale 1
    magick "$here/.icon-build/rendered.png" -depth 8 protogrid-1024.png
    xcrun actool "$here/protogrid.icon" --compile "$here/.icon-build" \
        --output-partial-info-plist "$here/.icon-build/Info.plist" --app-icon protogrid \
        --enable-on-demand-resources NO --target-device mac \
        --minimum-deployment-target 11.0 --platform macosx \
        --notices --warnings --errors --output-format human-readable-text
    cp .icon-build/Assets.car Assets.car
    cp .icon-build/protogrid.icns protogrid.icns
    rm -rf .icon-build
    for size in 512 256 128 64 32; do
        magick protogrid-1024.png -resize "${size}x${size}" "protogrid-${size}.png"
    done
    magick protogrid-1024.png -define icon:auto-resize=256,128,64,48,32,16 protogrid.ico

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
