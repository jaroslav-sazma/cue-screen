#!/usr/bin/env bash
# Builds what is handed out: Cue: Screen & Share as a disk image, Cue: Detect & Display as an
# installer package. Each app is archived in Release, exported signed with the team's Developer ID,
# checked, notarized and stapled; the disk image and the package are then signed, notarized and
# stapled in turn. Runs in the owner's Terminal, not in a sandbox: it needs the Xcode account, the
# login keychain and Apple's notary service. CONTRIBUTING.md, "Release", has the setup.
#
#   tools/release.sh [screen|display]   (both without an argument)
#   NOTARY_PROFILE=name tools/release.sh   (notary credentials from another keychain profile)
set -euo pipefail

team=ZMAK33FWYB
profile=${NOTARY_PROFILE:-cue-notary}
products=${1:-}
[ $# -le 1 ] || products=usage
case $products in
'' | screen | display) ;;
*) echo "usage: tools/release.sh [screen|display]" >&2; exit 2 ;;
esac
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

fail() { echo "release: $*" >&2; exit 1; }
wants() { [ -z "$products" ] || [ "$products" = "$1" ]; }

[ -z "$(git status --porcelain)" ] || fail "the working tree has uncommitted changes; commit first"
identity=$(security find-identity -v -p codesigning |
  awk -v t="($team)" '/"Developer ID Application: / && index($0, t) { print $2; exit }')
[ -n "$identity" ] || fail "no Developer ID Application certificate of team $team in the keychain"
if wants display; then
  # pkgbuild finds its identity by name only, not by hash, so the name has to be unique.
  installer=$(security find-identity -v -p basic |
    awk -F'"' -v t="($team)" '$2 ~ /^Developer ID Installer: / && index($2, t) { print $2 }')
  [ -n "$installer" ] || fail "no Developer ID Installer certificate of team $team in the keychain"
  [ "$(wc -l <<<"$installer")" -eq 1 ] ||
    fail "several Developer ID Installer certificates of team $team in the keychain; keep one"
fi
if wants screen; then
  [ -x "$HOME/.cargo/bin/cargo" ] || command -v cargo >/dev/null ||
    fail "no Rust toolchain, which Cue Screen's core needs: install it from https://rustup.rs"
fi
xcrun notarytool history --keychain-profile "$profile" >/dev/null 2>&1 ||
  fail "no working notary credentials under the keychain profile $profile"

# Sets version, build and out for a target, and refuses a version and build released before.
prepare() {
  local settings
  settings=$(xcodebuild -project "$1" -target "$2" -configuration Release -showBuildSettings \
    2>/dev/null) || fail "xcodebuild cannot read the build settings of $2 from $1"
  version=$(awk '$1 == "MARKETING_VERSION" { print $3; exit }' <<<"$settings")
  build=$(awk '$1 == "CURRENT_PROJECT_VERSION" { print $3; exit }' <<<"$settings")
  [ -n "$version" ] && [ -n "$build" ] || fail "cannot read the version of $2 from $1"
  out=$root/build/release/$3-$version-$build
  [ ! -e "$out/$4-$version.$5.sha256" ] ||
    fail "$4 $version ($build) was already released; raise CURRENT_PROJECT_VERSION for a new build"
}

check_code() {
  local details entitlements name
  name=$(basename "$1")
  codesign --verify --deep --strict "$1"
  details=$(codesign -dvv "$1" 2>&1)
  grep -q "^Authority=Developer ID Application: .*($team)$" <<<"$details" ||
    fail "$name is not signed with the team's Developer ID"
  grep -q "^TeamIdentifier=$team$" <<<"$details" || fail "the team of $name is not $team"
  grep -q "^CodeDirectory .*flags=.*runtime" <<<"$details" ||
    fail "$name lacks the hardened runtime"
  grep -q "^Timestamp=" <<<"$details" || fail "the signature of $name has no secure timestamp"
  entitlements=$(codesign -d --entitlements - --xml "$1" 2>/dev/null)
  ! grep -q "get-task-allow" <<<"$entitlements" || fail "$name carries get-task-allow"
  [ "$(plutil -extract CFBundleShortVersionString raw "$1/Contents/Info.plist")" = "$version" ] &&
    [ "$(plutil -extract CFBundleVersion raw "$1/Contents/Info.plist")" = "$build" ] ||
    fail "$name is not version $version ($build)"
}

notarize() {
  local result id status
  echo "notarizing $(basename "$1"): waiting for Apple's verdict, usually minutes, silent meanwhile"
  result=$(xcrun notarytool submit "$1" --keychain-profile "$profile" --wait \
    --output-format json) || true
  id=$(plutil -extract id raw - <<<"$result" 2>/dev/null) || fail "notarytool answered: $result"
  status=$(plutil -extract status raw - <<<"$result")
  if [ "$status" != Accepted ]; then
    xcrun notarytool log "$id" --keychain-profile "$profile" >&2 || true
    fail "notarization of $(basename "$1") ended $status (submission $id)"
  fi
  echo "notarized $(basename "$1"): submission $id"
}

export_app() {
  local project=$1 scheme=$2 derived=$3
  rm -rf "$out"
  mkdir -p "$out"
  xcodebuild -project "$project" -scheme "$scheme" -configuration Release \
    -derivedDataPath "$derived" -archivePath "$out/$scheme.xcarchive" \
    -allowProvisioningUpdates archive
  xcodebuild -exportArchive -archivePath "$out/$scheme.xcarchive" \
    -exportOptionsPlist tools/ExportOptions.plist -exportPath "$out/export" \
    -allowProvisioningUpdates
}

staple_app() {
  ditto -c -k --keepParent "$1" "$out/notarize-app.zip"
  notarize "$out/notarize-app.zip"
  xcrun stapler staple "$1"
  rm "$out/notarize-app.zip"
  xcrun stapler validate "$1"
  spctl --assess --type execute --verbose=2 "$1"
}

summary=()

release_screen() {
  local app dmg stage entitlements profile_name profile_expiry
  prepare apps/client/Screen.xcodeproj Screen screen Cue-Screen dmg
  dmg="$out/Cue-Screen-$version.dmg"
  export_app apps/client/Screen.xcodeproj Screen build/client

  app="$out/export/Cue Screen.app"
  [ -d "$app" ] || fail "the export holds no Cue Screen.app"
  check_code "$app"
  [ -f "$app/Contents/Resources/THIRD-PARTY-LICENSES.txt" ] ||
    fail "Cue Screen.app lacks THIRD-PARTY-LICENSES.txt"
  tools/third-party-licenses.sh | cmp -s - "$app/Contents/Resources/THIRD-PARTY-LICENSES.txt" ||
    fail "THIRD-PARTY-LICENSES.txt in Cue Screen.app does not match tools/third-party-licenses.sh"
  entitlements=$(codesign -d --entitlements - --xml "$app" 2>/dev/null)
  [ "$(plutil -extract keychain-access-groups.0 raw - <<<"$entitlements" 2>/dev/null)" \
    = "$team.app.cue.screen" ] ||
    fail "Cue Screen.app lacks the keychain-access-groups entitlement $team.app.cue.screen"
  security cms -D -i "$app/Contents/embedded.provisionprofile" >"$out/profile.plist"
  profile_name=$(plutil -extract Name raw "$out/profile.plist")
  profile_expiry=$(plutil -extract ExpirationDate raw "$out/profile.plist")
  rm "$out/profile.plist"
  staple_app "$app"

  stage=$out/dmg
  mkdir -p "$stage"
  ditto "$app" "$stage/Cue Screen.app"
  ln -s /Applications "$stage/Applications"
  cp LICENSE NOTICE "$app/Contents/Resources/THIRD-PARTY-LICENSES.txt" "$stage/"
  hdiutil create -volname "Cue Screen $version" -srcfolder "$stage" -format UDZO -ov "$dmg"
  rm -rf "$stage"
  codesign --sign "$identity" --timestamp "$dmg"
  notarize "$dmg"
  xcrun stapler staple "$dmg"
  xcrun stapler validate "$dmg"
  spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"
  (cd "$out" && shasum -a 256 "$(basename "$dmg")" >"$(basename "$dmg").sha256")

  summary+=("Cue: Screen & Share $version ($build), profile $profile_name, expires $profile_expiry"
    "$dmg" "$(cat "$dmg.sha256")")
}

release_display() {
  local app pkg signature
  prepare apps/host/Display.xcodeproj Display display Cue-Display pkg
  pkg="$out/Cue-Display-$version.pkg"
  export_app apps/host/Display.xcodeproj Display build/host

  app="$out/export/Cue Display.app"
  [ -d "$app" ] || fail "the export holds no Cue Display.app"
  check_code "$app"
  check_code "$app/Contents/Helpers/Cue Display Agent.app"
  [ -f "$app/Contents/Resources/LICENSE" ] && [ -f "$app/Contents/Resources/NOTICE" ] ||
    fail "Cue Display.app lacks LICENSE or NOTICE"
  staple_app "$app"

  tools/build-display-pkg.sh "$app" "$pkg" "$installer" >/dev/null
  signature=$(pkgutil --check-signature "$pkg")
  grep -q "Developer ID Installer: .*($team)" <<<"$signature" ||
    fail "the package is not signed with the team's Developer ID Installer certificate"
  grep -q "Signed with a trusted timestamp" <<<"$signature" ||
    fail "the package's signature has no trusted timestamp"
  notarize "$pkg"
  xcrun stapler staple "$pkg"
  xcrun stapler validate "$pkg"
  spctl --assess --type install --verbose=2 "$pkg"
  (cd "$out" && shasum -a 256 "$(basename "$pkg")" >"$(basename "$pkg").sha256")

  summary+=("Cue: Detect & Display $version ($build)" "$pkg" "$(cat "$pkg.sha256")")
}

# Both are checked before either is built, so that a run never stops halfway on a version that
# was released already.
if wants screen; then prepare apps/client/Screen.xcodeproj Screen screen Cue-Screen dmg; fi
if wants display; then prepare apps/host/Display.xcodeproj Display display Cue-Display pkg; fi
if wants screen; then release_screen; fi
if wants display; then release_display; fi

echo
echo "from $(git rev-parse --short HEAD):"
printf '%s\n' "${summary[@]}"
