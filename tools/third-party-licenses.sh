#!/bin/sh
# Writes THIRD-PARTY-LICENSES.txt of Cue: Screen & Share to standard output: every crate in the
# normal dependency graph of cue-ffi for the targets given, aarch64-apple-darwin when none is, the
# Rust core the app links, with the license, notice and copyright files from the crate's source,
# then the notice of the code adapted from other projects. A license in a crate's expression for
# which the crate ships no file gets its standard text from LICENSES/. Cargo runs offline, so the
# crates have to be downloaded, as a build of the core does. The output holds no path of the
# computer it was made on.
#
#   tools/third-party-licenses.sh > THIRD-PARTY-LICENSES.txt
#   tools/third-party-licenses.sh aarch64-linux-android x86_64-linux-android > ...
set -eu
export LC_ALL=C

fail() { echo "third-party-licenses: $*" >&2; exit 1; }

cargo="$HOME/.cargo/bin/cargo"
if [ ! -x "$cargo" ]; then
    cargo=$(command -v cargo || true)
fi
[ -n "$cargo" ] || fail "Cargo was not found in ~/.cargo/bin or on the PATH"

root=$(cd "$(dirname "$0")/.." && pwd)
core="$root/core"
registry="${CARGO_HOME:-$HOME/.cargo}/registry/src"
# Not a tab: read merges empty fields around a whitespace separator, and Cargo drops control
# characters from the format.
sep="|"
rule="================================================================================"

# The workspace's own crates, cue-ffi and cue-rfb, are the app's own code and are left out.
# Cargo names the source of every crate not from crates.io in parentheses after its version.
[ "$#" -gt 0 ] || set -- aarch64-apple-darwin
targets=""
for target in "$@"; do
    case $target in
        *[!a-z0-9_-]* | "") fail "$target is not a target triple" ;;
    esac
    targets="$targets --target $target"
done

# The targets are checked above, so they split into words safely.
# shellcheck disable=SC2086
crates=$("$cargo" tree --manifest-path "$core/Cargo.toml" --locked --offline -p cue-ffi \
    -e normal $targets --prefix none --format "{p}$sep{l}$sep{r}") ||
    fail "cargo tree failed; build the core or run cargo fetch in core/ first"
# Each target's tree ends with an empty line.
crates=$(printf '%s\n' "$crates" | sed 's/ (\*)$//' | grep -vE '^cue-(ffi|rfb) v[^ ]+ \(/' |
    grep . | sort -u)
foreign=$(printf '%s\n' "$crates" | cut -d "$sep" -f 1 | sed 's/ (proc-macro)$//' |
    grep -F ' (' | head -n 1) || true
[ -z "$foreign" ] || fail "$foreign is not from crates.io"
count=$(printf '%s\n' "$crates" | grep -c .) || fail "cargo tree listed no crate"

# Prints the SPDX identifiers of the licenses whose texts a file holds, each followed by a space.
licenses_in() {
    awk '{ text = text " " $0 }
    END {
        gsub(/[ \t\r\f]+/, " ", text)
        if (index(text, "to any person obtaining a copy of this"))
            printf "MIT "
        if (index(text, "Apache License") && index(text, "Version 2.0, January 2004"))
            printf "Apache-2.0 "
        if (index(text, "Redistribution and use in source and binary forms") &&
            index(text, "Neither the name"))
            printf "BSD-3-Clause "
        if (index(text, "This software is provided \047as-is\047, without any express"))
            printf "Zlib "
        if (index(text, "UNICODE LICENSE V3"))
            printf "Unicode-3.0 "
    }' "$1"
}

text() {
    awk '{ sub(/\r$/, ""); print }' "$1"
}

cat <<EOF
Third-party licenses of Cue: Screen & Share
===========================================

Cue: Screen & Share is free software under the GNU General Public License, version 3 or later;
its source is at https://github.com/jaroslav-sazma/cue-screen.

Its core, written in Rust, is linked into the app and is built from the $count crates from
crates.io listed below, each with its version, the license it declares, its repository and the
license, notice and copyright files that come with its source. A crate under a choice of licenses,
such as "MIT OR Apache-2.0", is used under the one its recipient chooses, and the texts of all of
them are here. The procedural macros among the crates, and the crates only they use, are not
linked into the app: they run when it is built and generate part of its code. The core also
contains code adapted from the projects named after the crates.
EOF

standard=""
while IFS=$sep read -r package license repository; do
    name=${package%% *}
    version=${package#* v}
    version=${version%% *}
    dir=""
    for candidate in "$registry"/*/"$name-$version"; do
        if [ -f "$candidate/Cargo.toml" ]; then
            dir=$candidate
            break
        fi
    done
    [ -n "$dir" ] || fail "the source of $name $version is not in $registry; run cargo fetch"

    echo
    echo "$rule"
    printf '%s %s\nLicense: %s\nRepository: %s\n' "$name" "$version" \
        "${license:-see the files below}" "${repository:-none given}"
    covered=" "
    texts=0
    for file in "$dir"/* "$dir"/LICENSES/*; do
        [ -f "$file" ] || continue
        relative=${file#"$dir"/}
        case $relative in
            [Ll][Ii][Cc][Ee][Nn][CcSs][Ee]* | [Cc][Oo][Pp][Yy][Ii][Nn][Gg]* | \
                [Cc][Oo][Pp][Yy][Rr][Ii][Gg][Hh][Tt]* | [Nn][Oo][Tt][Ii][Cc][Ee]* | \
                [Uu][Nn][Ll][Ii][Cc][Ee][Nn][Ss][Ee]*) ;;
            *) continue ;;
        esac
        covered="$covered$(licenses_in "$file")"
        texts=$((texts + 1))
        printf '\n--- %s ---\n\n' "$relative"
        text "$file"
    done
    for id in $(printf '%s' "$license" | tr '()/' '   ' | awk '{
        for (i = 1; i <= NF; i++)
            if ($i == "WITH") i++
            else if ($i != "AND" && $i != "OR") print $i
    }'); do
        case $covered in *" $id "*) continue ;; esac
        [ -f "$root/LICENSES/$id.txt" ] ||
            fail "$name $version ships no text of $id, and LICENSES/$id.txt is missing; add it"
        printf '\nNo file of this crate holds the text of %s; its standard text is under\n' "$id"
        echo "\"Standard license texts\" at the end of this file."
        case " $standard " in *" $id "*) ;; *) standard="$standard $id" ;; esac
        texts=$((texts + 1))
    done
    [ "$texts" -gt 0 ] || fail "$name $version ships no license file and declares no license"
done <<EOF
$crates
EOF

echo
echo "$rule"
cat <<EOF
Code adapted from other projects

The implementation of Apple's protocol in the core follows the protocol documentation of these
projects and adapts message layouts and constants from it, and its decoder of Apple's Adaptive
tiles is adapted from OpenSSC's crates/rfb-proto/src/mvs.rs. Both are under the MIT License:

zDesk, https://github.com/andrewtheguy/zdesk
Copyright (c) 2026 Andrew Chen

OpenSSC, https://github.com/tai/openssc
Copyright (c) 2026 Taisuke Yamada

EOF
sed -n '/^Permission is hereby granted/,$p' "$root/LICENSES/MIT.txt"

if [ -n "$standard" ]; then
    echo
    echo "$rule"
    echo "Standard license texts"
    for id in $(printf '%s\n' $standard | sort); do
        printf '\n--- %s ---\n\n' "$id"
        text "$root/LICENSES/$id.txt"
    done
fi
