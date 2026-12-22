#!/bin/sh
# Builds cue-ffi, the Rust core of Cue: Screen & Share, as a static library for the client's
# Xcode build and puts it where the app links it from, with THIRD-PARTY-LICENSES.txt beside it for
# the app's Resources. The Run Script phase of the project's CueCore target runs it at every build
# and Cargo skips what is up to date; Debug builds Cargo's dev profile, Release its release profile.
# Cargo reads the crates' sources and ~/.cargo and writes a build folder of its own, which a
# sandboxed script phase may not, so CueCore alone builds with ENABLE_USER_SCRIPT_SANDBOXING off.
set -eu

: "${CONFIGURATION:?set by Xcode}" "${PROJECT_TEMP_DIR:?set by Xcode}"
: "${BUILT_PRODUCTS_DIR:?set by Xcode}"

cargo="$HOME/.cargo/bin/cargo"
if [ ! -x "$cargo" ]; then
    cargo=$(command -v cargo || true)
fi
if [ -z "$cargo" ]; then
    echo "error: Cargo was not found in ~/.cargo/bin or on the PATH. Install Rust from" \
        "https://rustup.rs and build again." >&2
    exit 1
fi

tools=$(cd "$(dirname "$0")" && pwd)
core=$(cd "$tools/../core" && pwd)
target=aarch64-apple-darwin
target_dir="$PROJECT_TEMP_DIR/cargo"
case "$CONFIGURATION" in
    Release) profile=release ;;
    *) profile=debug ;;
esac

cd "$core"
if [ "$profile" = release ]; then
    "$cargo" build --locked --release -p cue-ffi --lib --target "$target" --target-dir "$target_dir"
else
    "$cargo" build --locked -p cue-ffi --lib --target "$target" --target-dir "$target_dir"
fi

# Copied only when it changed, so that an unchanged core does not relink the app.
library="$target_dir/$target/$profile/libcue_ffi.a"
mkdir -p "$BUILT_PRODUCTS_DIR"
if ! cmp -s "$library" "$BUILT_PRODUCTS_DIR/libcue_ffi.a"; then
    cp "$library" "$BUILT_PRODUCTS_DIR/libcue_ffi.a"
fi

# The licenses follow from the lockfile, the manifests, LICENSES/ and the generator, so they are
# made again only when one of those is newer, and copied only when they changed.
licenses="$PROJECT_TEMP_DIR/THIRD-PARTY-LICENSES.txt"
if [ ! -f "$licenses" ] ||
    [ -n "$(find "$core" \( -name Cargo.toml -o -name Cargo.lock \) -newer "$licenses")" ] ||
    [ -n "$(find "$tools/../LICENSES" "$tools/third-party-licenses.sh" -newer "$licenses")" ]; then
    "$tools/third-party-licenses.sh" >"$licenses.new"
    mv "$licenses.new" "$licenses"
fi
if ! cmp -s "$licenses" "$BUILT_PRODUCTS_DIR/THIRD-PARTY-LICENSES.txt"; then
    cp "$licenses" "$BUILT_PRODUCTS_DIR/THIRD-PARTY-LICENSES.txt"
fi
