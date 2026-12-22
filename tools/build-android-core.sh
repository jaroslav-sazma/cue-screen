#!/bin/sh
# Builds cue-ffi, the Rust core of Cue: Screen & Share, as the shared library of the Android app,
# for arm64-v8a (phones) and x86_64 (the emulator), and puts each stripped copy under the jniLibs
# directory the Gradle build names, with THIRD-PARTY-LICENSES.txt where it asks for it. The
# Gradle task cargoCore<Variant> of :app runs it before the native libraries are merged, and Cargo
# skips what is up to date; Debug builds Cargo's dev profile, Release its release profile. Cargo
# builds into build/android/cargo of the repository, never into the source tree.
#
#   ANDROID_NDK_HOME=<ndk> tools/build-android-core.sh Debug|Release <jniLibs dir> <licenses file>
set -eu

fail() { echo "build-android-core: $*" >&2; exit 1; }

[ "$#" -eq 3 ] || fail "usage: build-android-core.sh Debug|Release <jniLibs dir> <licenses file>"
configuration=$1
output=$2
licenses=$3
case "$configuration" in
    Release) profile=release ;;
    Debug) profile=debug ;;
    *) fail "the configuration is Debug or Release, not $configuration" ;;
esac

cargo="$HOME/.cargo/bin/cargo"
if [ ! -x "$cargo" ]; then
    cargo=$(command -v cargo || true)
fi
[ -n "$cargo" ] || fail "Cargo was not found in ~/.cargo/bin or on the PATH; install Rust from" \
    "https://rustup.rs"
"$cargo" ndk --version >/dev/null 2>&1 ||
    fail "cargo-ndk is missing; install it with: cargo install cargo-ndk --locked"

: "${ANDROID_NDK_HOME:?set it to the NDK the Gradle build uses}"
[ -d "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt" ] ||
    fail "$ANDROID_NDK_HOME is not an NDK; install the one apps/android/app/build.gradle.kts names"
bin=$(find "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt" -maxdepth 2 -type d -name bin | head -n 1)
[ -x "$bin/llvm-strip" ] && [ -x "$bin/llvm-readelf" ] ||
    fail "the NDK at $ANDROID_NDK_HOME has no llvm-strip or llvm-readelf"

# The ABIs and their Rust targets, in step with abiFilters in apps/android/app/build.gradle.kts.
abis="arm64-v8a:aarch64-linux-android x86_64:x86_64-linux-android"
rustup="$HOME/.cargo/bin/rustup"
if [ -x "$rustup" ]; then
    installed=$("$rustup" target list --installed)
    for pair in $abis; do
        target=${pair#*:}
        printf '%s\n' "$installed" | grep -qx "$target" ||
            fail "the Rust target $target is missing; add it with: rustup target add $target"
    done
fi

tools=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$tools/.." && pwd)
target_dir="$root/build/android/cargo"

# The newest API level NDK r27 has headers for; the app's own floor, API 37, is above it.
platform=35
# Android 15 and later run on 16 KB pages: every LOAD segment is aligned to them. The library
# names itself, as the NDK's own do.
link_flags="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-soname,libcue_ffi.so"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="$link_flags"
export CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS="$link_flags"

set --
for pair in $abis; do
    set -- "$@" -t "${pair%%:*}"
done
# The shared library only here: cue-ffi's manifest names the static one and the rlib, so that the
# macOS build links no shared library it does not use.
cd "$root/core"
if [ "$profile" = release ]; then
    "$cargo" ndk "$@" -P "$platform" rustc --locked --release -p cue-ffi --lib \
        --crate-type cdylib --target-dir "$target_dir"
else
    "$cargo" ndk "$@" -P "$platform" rustc --locked -p cue-ffi --lib --crate-type cdylib \
        --target-dir "$target_dir"
fi

# A Debug library keeps its symbols for the stack traces of a crash; a Release one keeps only
# what loading it needs.
if [ "$profile" = release ]; then
    strip="--strip-unneeded"
else
    strip="--strip-debug"
fi
for pair in $abis; do
    abi=${pair%%:*}
    target=${pair#*:}
    built="$target_dir/$target/$profile/libcue_ffi.so"
    [ -f "$built" ] || fail "Cargo built no $built"
    stripped="$target_dir/$target/$profile/libcue_ffi.stripped.so"
    "$bin/llvm-strip" $strip -o "$stripped" "$built"
    misaligned=$("$bin/llvm-readelf" -lW "$stripped" | awk '$1 == "LOAD" && $NF != "0x4000"')
    [ -z "$misaligned" ] || fail "$abi: a LOAD segment of libcue_ffi.so is not 16 KB aligned"
    "$bin/llvm-readelf" -dW "$stripped" | grep -q 'SONAME.*\[libcue_ffi\.so\]' ||
        fail "$abi: libcue_ffi.so does not name itself libcue_ffi.so"
    mkdir -p "$output/$abi"
    # Copied only when it changed, so that an unchanged core does not repackage the app.
    if ! cmp -s "$stripped" "$output/$abi/libcue_ffi.so"; then
        cp "$stripped" "$output/$abi/libcue_ffi.so"
    fi
done

targets=""
for pair in $abis; do
    targets="$targets ${pair#*:}"
done
mkdir -p "$(dirname "$licenses")"
# The targets are fixed above, so they split into words safely.
# shellcheck disable=SC2086
"$tools/third-party-licenses.sh" $targets >"$licenses.new"
if cmp -s "$licenses.new" "$licenses"; then
    rm "$licenses.new"
else
    mv "$licenses.new" "$licenses"
fi
