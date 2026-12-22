#!/bin/sh
# Packs Cue: Detect & Display into an installer package and prints the package's path. With no
# argument or a configuration it builds that configuration, Debug by default, into an unsigned
# package for testing; run it outside any sandbox. tools/release.sh passes the exported app and the
# package to write, as absolute paths, and the Developer ID Installer identity that signs it.
#   tools/build-display-pkg.sh [Debug|Release]
#   tools/build-display-pkg.sh APP PACKAGE IDENTITY
set -eu
CDPATH='' cd -- "$(dirname "$0")/.."
usage() {
	echo "Usage: $0 [Debug|Release]" >&2
	echo "       $0 APP PACKAGE IDENTITY" >&2
	exit 2
}
case $# in
0 | 1)
	configuration=${1:-Debug}
	case $configuration in
	Debug | Release) ;;
	*) usage ;;
	esac
	source="build/host/Build/Products/$configuration/Cue Display.app"
	package=
	identity=
	mkdir -p build/host/pkg
	rm -f build/host/pkg/Cue-Display-*-"$configuration".pkg
	xcodebuild -project apps/host/Display.xcodeproj -scheme Display -configuration "$configuration" \
		-destination 'platform=macOS' -derivedDataPath build/host -quiet build >&2
	;;
3)
	source=$1
	package=$2
	identity=$3
	if [ ! -d "$source" ]; then
		echo "$0: no app at $source" >&2
		exit 1
	fi
	;;
*) usage ;;
esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root=$work/root
app="$root/Applications/Cue Display.app"

mkdir -p "$root/Applications" "$root/Library/LaunchAgents"
# macOS may still tag the copy with com.apple.provenance, which cannot be removed; pkgbuild then
# carries it as AppleDouble entries, which Installer turns back into the attribute. It does not
# affect the signature.
ditto --norsrc --noextattr "$source" "$app"
cp apps/host/Installer/app.cue.display.agent.plist "$root/Library/LaunchAgents/"

# Without this, Installer may "relocate" the app to wherever another copy with the same bundle
# identifier sits, and the LaunchAgent would point at nothing.
pkgbuild --analyze --root "$root" "$work/components.plist" >/dev/null
i=0
while /usr/libexec/PlistBuddy -c "Print :$i" "$work/components.plist" >/dev/null 2>&1; do
	/usr/libexec/PlistBuddy -c "Delete :$i:BundleIsRelocatable" "$work/components.plist" 2>/dev/null || true
	/usr/libexec/PlistBuddy -c "Add :$i:BundleIsRelocatable bool false" "$work/components.plist"
	i=$((i + 1))
done

version=$(/usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" "$app/Contents/Info.plist")
if [ -z "$package" ]; then
	package="build/host/pkg/Cue-Display-$version-$configuration.pkg"
fi
if [ -n "$identity" ]; then
	set -- --sign "$identity" --timestamp
else
	set --
fi
pkgbuild --root "$root" --component-plist "$work/components.plist" \
	--scripts apps/host/Installer/scripts --identifier app.cue.display.pkg --version "$version" \
	--install-location / "$@" "$package" >/dev/null
echo "$package"
