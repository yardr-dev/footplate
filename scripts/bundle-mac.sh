#!/bin/sh
# Builds target/Footplate.app from the release binary, for macOS only: the
# icon's sizes are scaled with sips (all but the 16 and 32 pixel ones, which
# are renders of their own) and packed with iconutil, which no other system
# has. Run it after `cargo build --release`. There is no
# installer: the bundle is for the machine that built it, signed ad hoc and
# not notarized. With two arguments another binary is bundled elsewhere,
# and a third names the NOTICE the app carries in place of the repository's.
# The release script uses all three for each darwin target:
# `scripts/bundle-mac.sh <binary> <app> [<notice>]`, the notice made for that
# target by scripts/notices.py.
#
# FOOTPLATE_RELEASE_SIGN_IDENTITY, the name of a "Developer ID Application"
# identity of the keychain, signs the bundle with it instead, with the
# hardened runtime and a secure timestamp, which Apple's notary service asks
# of a signature. Notarizing is the release script's, which asks for a
# notary profile beside the identity (docs/building.md, "Building").
#
# The bundle asks the system for the microphone and for nothing else, for a
# voice session (src/audio.rs): the Info.plist says why, which is what the
# system shows when it asks, and the signature, either kind, carries the one
# entitlement the hardened runtime wants for it.
set -e

if [ "$(uname -s)" != Darwin ]; then
    echo "bundle-mac.sh: a macOS bundle is built on macOS (sips, iconutil)" >&2
    exit 1
fi

if [ $# -ne 0 ] && [ $# -ne 2 ] && [ $# -ne 3 ]; then
    echo "bundle-mac.sh: usage: scripts/bundle-mac.sh [<binary> <app> [<notice>]]" >&2
    exit 2
fi

cd "$(dirname "$0")/.."
. ./scripts/codesign-retry.sh
binary=${1:-target/release/footplate}
icon=assets/icon.png
app=${2:-target/Footplate.app}
notice=${3:-NOTICE}

if [ ! -x "$binary" ]; then
    echo "bundle-mac.sh: no $binary: run cargo build --release first" >&2
    exit 1
fi
if [ ! -f "$notice" ]; then
    echo "bundle-mac.sh: no $notice" >&2
    exit 1
fi

# From nothing each time, so no file of an earlier bundle is left in it.
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/footplate"
# The license and the notices go with every copy of the program, which the MIT
# parts built into it ask for (NOTICE). In before the signing, which seals what
# is in the app, so that a file added after it would break it.
cp LICENSE "$app/Contents/Resources/"
cp "$notice" "$app/Contents/Resources/NOTICE"

# What is made on the way and stays out of the bundle: the icon's sizes, and
# the entitlements the signature carries.
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' 0
trap 'exit 1' HUP INT TERM
# iconutil goes by the directory's ending and by these names: each size in
# points, and again at twice the pixels. The rule for which picture a size
# takes is by the pixels drawn: at 16 and 32 the line of the mark is
# thicker, so that it does not go faint, and those are the small mark's own
# renders (assets/footplate-small.svg), not a scaling of the master, which
# would soften them. 64 pixels and up are the macOS frame, scaled from it.
iconset=$scratch/footplate.iconset
mkdir "$iconset"
member() {
    case "$2" in
        16 | 32) cp "assets/icon-small-$2.png" "$iconset/$1.png" ;;
        *) sips -z "$2" "$2" "$icon" --out "$iconset/$1.png" >/dev/null ;;
    esac
}
for size in 16 32 128 256 512; do
    member "icon_${size}x${size}" "$size"
    member "icon_${size}x${size}@2x" "$((size * 2))"
done
iconutil --convert icns --output "$app/Contents/Resources/footplate.icns" "$iconset"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>Footplate</string>
    <key>CFBundleIdentifier</key>
    <string>dev.yardr.footplate</string>
    <key>CFBundleExecutable</key>
    <string>footplate</string>
    <key>CFBundleIconFile</key>
    <string>footplate</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSMicrophoneUsageDescription</key>
    <string>footplate listens through the microphone only while a voice session you start stands, so that you can talk with the yard by voice.</string>
</dict>
</plist>
PLIST

# The one entitlement the bundle carries, for the microphone alone: the
# hardened runtime of a release's signature holds the microphone back without
# it. A builder's ad hoc signature carries it too, so that both bundles ask
# alike. It is written here, as the Info.plist is, and only the signature
# keeps it.
entitlements=$scratch/footplate.entitlements
cat >"$entitlements" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>com.apple.security.device.audio-input</key>
    <true/>
</dict>
</plist>
PLIST

# Signed as a bundle, the signature carries the bundle's id, which the
# system files its notifications under, where the linker signed the binary
# alone, under a name of its own making. --force replaces that signature.
identity=${FOOTPLATE_RELEASE_SIGN_IDENTITY:-}
if [ -n "$identity" ]; then
    # The notary service refuses a signature without the hardened runtime or
    # without a secure timestamp, so both are asked for; and the signature
    # is checked here, so that one that does not hold fails here and not
    # after the wait for Apple.
    codesign_retry --force --options runtime --timestamp --entitlements "$entitlements" --sign "$identity" "$app"
    codesign --verify --strict "$app"
else
    # Ad hoc, with no identity: a builder's or a contributor's build.
    codesign --force --entitlements "$entitlements" --sign - "$app"
fi

echo "$app"
