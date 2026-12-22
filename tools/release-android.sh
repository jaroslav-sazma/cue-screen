#!/usr/bin/env bash
# Builds what is handed out of the Android app of Cue: Screen & Share: the signed APK for GitHub
# Releases and the signed bundle for Google Play, both from the committed tree and with the key that
# apps/android/keystore.properties names. It checks the tree and the key first, runs the checks,
# builds both, verifies the signatures, that both carry the same certificate, the version and the
# 16 KB alignment, and puts the artefacts with their SHA-256 and the R8 mapping into
# build/release/android-<version>-<code>/. Runs in the owner's Terminal, outside any sandbox.
# CONTRIBUTING.md, "Release", "The Android app", has the setup.
#
#   tools/release-android.sh               (the release)
#   tools/release-android.sh --rehearsal   (never signed, even where keystore.properties exists;
#                                           uncommitted changes allowed; nothing to hand out)
set -euo pipefail

rehearsal=false
case "${1:-}" in
'') ;;
--rehearsal) rehearsal=true ;;
*) echo "usage: tools/release-android.sh [--rehearsal]" >&2; exit 2 ;;
esac
root=$(cd "$(dirname "$0")/.." && pwd)
android=$root/apps/android
cd "$root"

fail() { echo "release-android: $*" >&2; exit 1; }

if ! $rehearsal; then
  [ -z "$(git status --porcelain)" ] || fail "the working tree has uncommitted changes; commit first"
  [ -f "$android/keystore.properties" ] ||
    fail "no apps/android/keystore.properties; copy keystore.example.properties and fill it in"
fi

# Gradle runs on JDK 21; Android Studio's runtime is one where no other is set.
studio_jbr="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
if [ -z "${JAVA_HOME:-}" ] && [ -d "$studio_jbr" ]; then
  export JAVA_HOME=$studio_jbr
fi
[ -n "${JAVA_HOME:-}" ] || fail "set JAVA_HOME to a JDK 21, such as Android Studio's runtime"
sdk=${ANDROID_HOME:-}
if [ -z "$sdk" ] && [ -f "$android/local.properties" ]; then
  sdk=$(sed -n 's/^sdk\.dir=//p' "$android/local.properties")
fi
sdk=${sdk:-$HOME/Library/Android/sdk}
tools=$(find "$sdk/build-tools" -mindepth 1 -maxdepth 1 -type d 2>/dev/null | sort -V | tail -n 1)
[ -n "$tools" ] && [ -x "$tools/apksigner" ] && [ -x "$tools/zipalign" ] && [ -x "$tools/aapt2" ] ||
  fail "no build tools with apksigner, zipalign and aapt2 in $sdk/build-tools"

gradle_file=$android/app/build.gradle.kts
code=$(sed -n 's/^ *versionCode = \([0-9][0-9]*\)$/\1/p' "$gradle_file")
version=$(sed -n 's/^ *versionName = "\([^"]*\)"$/\1/p' "$gradle_file")
[ -n "$code" ] && [ -n "$version" ] || fail "cannot read versionCode and versionName from $gradle_file"
name=android-$version-$code
$rehearsal && name=$name-rehearsal
out=$root/build/release/$name
if $rehearsal; then
  rm -rf "$out"
else
  ! git rev-parse -q --verify "refs/tags/android-v$version" >/dev/null ||
    fail "the tag android-v$version exists; raise versionName for a new release"
  for built in "$root"/build/release/android-*-"$code"; do
    [ ! -e "$built" ] ||
      fail "versionCode $code was built before, in $built; raise versionCode for a new build"
  done
fi

outputs=$root/build/android/app/outputs
# An artefact of an earlier build must not be taken for this one's.
rm -rf "$outputs/apk/release" "$outputs/bundle/release"
gradle_args=(--no-configuration-cache)
# The rehearsal must never sign, even where apps/android/keystore.properties exists.
$rehearsal && gradle_args+=(-Pcue.unsigned=true)

echo "building Cue: Screen & Share $version ($code) for Android"
(cd "$android" &&
  ./gradlew "${gradle_args[@]}" lintRelease test detekt check assembleRelease bundleRelease)

if $rehearsal; then
  apk=$outputs/apk/release/app-release-unsigned.apk
else
  apk=$outputs/apk/release/app-release.apk
fi
aab=$outputs/bundle/release/app-release.aab
mapping=$outputs/mapping/release/mapping.txt
for file in "$apk" "$aab" "$mapping"; do
  [ -f "$file" ] || fail "the build made no $(basename "$file")"
done

badging=$("$tools/aapt2" dump badging "$apk")
grep -q "^package: name='app.cue.screen' versionCode='$code' versionName='$version'" <<<"$badging" ||
  fail "the APK is not app.cue.screen $version ($code)"
"$tools/zipalign" -c -P 16 4 "$apk" || fail "the APK is not aligned to 16 KB pages"

if $rehearsal; then
  ! "$tools/apksigner" verify "$apk" >/dev/null 2>&1 || fail "the rehearsal's APK is signed"
  ! unzip -Z1 "$aab" | grep -q -E '^META-INF/[^/]+\.(RSA|DSA|EC)$' ||
    fail "the rehearsal's bundle is signed"
else
  certificate=$("$tools/apksigner" verify --verbose --print-certs "$apk") || fail "the APK's signature does not verify"
  # The label of the digest differs between build tools and with --verbose: "Signer #1" or
  # "V2 Signer:", "V3.1 Signer:" and so on; the line always ends in "certificate SHA-256 digest:".
  digest=$(sed -E -n 's/^(Signer #1|V[0-9.]+ Signer( #1)?:) certificate SHA-256 digest: //p' \
    <<<"$certificate" | head -n 1)
  [ -n "$digest" ] || fail "the APK carries no signer"
  grep -q '^Verified using v2 scheme (APK Signature Scheme v2): true' <<<"$certificate" ||
    grep -q '^Verified using v3 scheme (APK Signature Scheme v3): true' <<<"$certificate" ||
    fail "the APK is signed with the v1 scheme alone"
  # Not -strict: it fails on every Android key, which is self-signed and so has no chain to verify.
  verified=$("$JAVA_HOME/bin/jarsigner" -verify "$aab") ||
    fail "the bundle's signature does not verify"
  grep -q '^jar verified\.' <<<"$verified" || fail "the bundle's signature does not verify"
  ! grep -q 'unsigned entries' <<<"$verified" || fail "the bundle has unsigned entries"
  bundle_digest=$("$JAVA_HOME/bin/keytool" -printcert -jarfile "$aab" |
    sed -n 's/^[[:space:]]*SHA256: //p' | head -n 1 | tr -d ':' | tr 'A-F' 'a-f')
  [ "$bundle_digest" = "$digest" ] || fail "the bundle is signed with another certificate than the APK"
fi

mkdir -p "$out"
cp "$apk" "$out/cue-screen-$version.apk"
cp "$aab" "$out/cue-screen-$version.aab"
cp "$mapping" "$out/mapping.txt"
(cd "$out" && for file in "cue-screen-$version.apk" "cue-screen-$version.aab"; do
  shasum -a 256 "$file" >"$file.sha256"
done)
if ! $rehearsal; then
  echo "$digest" >"$out/certificate-sha256.txt"
fi

echo
echo "Cue: Screen & Share $version ($code) for Android is in $out"
if $rehearsal; then
  echo "based on commit: $(git rev-parse HEAD)"
  echo "a rehearsal: unsigned, from the working tree; nothing here is to be handed out"
else
  echo "commit: $(git rev-parse HEAD)"
  echo "certificate SHA-256: $digest"
  echo "tag the commit android-v$version, upload the bundle to the closed test in Play Console and"
  echo "attach the APK, its .sha256 and mapping.txt to the GitHub release"
fi
