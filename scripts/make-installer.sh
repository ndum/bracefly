#!/bin/bash
# Builds Bracefly and makes what people download for macOS: the installer, a package that
# the Installer of macOS opens, and the disk image, from which the editor takes its
# updates.
#
# Both go to target/installer. Nothing is installed. The package is for the user who opens
# it and needs no administrator: the app goes into ~/Applications.
# Written for the bash 3.2 that macOS ships; whatever else it calls is part of macOS, too.
#
# The app is signed ad hoc and not by a developer whom Apple knows, so macOS refuses to
# open the package or the app the first time when it was downloaded.

set -eu
cd "$(dirname "$0")/.."
scripts/bundle-macos.sh

app=target/Bracefly.app
about() { plutil -extract "$1" raw "$app/Contents/Info.plist"; }
version=$(about CFBundleShortVersionString)
identifier=$(about CFBundleIdentifier)
system=$(about LSMinimumSystemVersion)
output=target/installer
name=$output/Bracefly-$version-arm64
folder=$(mktemp -d "${TMPDIR:-/tmp}/bracefly-installer.XXXXXX")
trap 'rm -rf "$folder"' EXIT
mkdir -p "$output"
rm -f "$name.pkg" "$name.dmg"

# The package. Beside its texts the Installer shows the icon, once for each appearance of
# macOS, with two pixels for one of the 128 that it is wide.
mkdir "$folder/app" "$folder/texts" "$folder/image"
cp -R "$app" "$folder/app/"
cp -R scripts/macos-installer/*.lproj "$folder/texts/"
for appearance in light dark; do
    sips --resampleHeightWidth 256 256 --setProperty format png \
        --setProperty dpiWidth 144 --setProperty dpiHeight 144 \
        assets/icon/bracefly.icns --out "$folder/texts/$appearance.png" >/dev/null
done
# An app that is named twice, as one that is no release, would be asked to quit twice.
sed -e "s/@VERSION@/$version/g" -e "s/@IDENTIFIER@/$identifier/g" -e "s/@SYSTEM@/$system/g" \
    scripts/macos-installer/distribution.xml |
    awk '!/<app id=/ || !seen[$0]++' >"$folder/distribution.xml"
pkgbuild --quiet --root "$folder/app" --component-plist scripts/macos-installer/components.plist \
    --identifier "$identifier" --version "$version" --install-location /Applications \
    --min-os-version "$system" --compression latest "$folder/Bracefly.pkg"
productbuild --quiet --distribution "$folder/distribution.xml" --resources "$folder/texts" \
    --package-path "$folder" "$name.pkg"
# What it puts in place has to be the app as it was signed.
pkgutil --expand-full "$name.pkg" "$folder/expanded"
codesign --verify --strict "$folder/expanded/Bracefly.pkg/Payload/Bracefly.app"

# The disk image, with the app beside a link to the folder Applications, onto which one
# drags it. hdiutil fills a disk for it and gives up when macOS is still looking at that new
# disk as it lets go of it ("Resource busy"), which is chance. So it gets five tries.
cp -R "$app" "$folder/image/"
ln -s /Applications "$folder/image/Applications"
try=1
until hdiutil create -volname "Bracefly $version" -srcfolder "$folder/image" \
    -fs APFS -format ULMO -ov "$name.dmg" >"$folder/said" 2>&1; do
    echo "The disk image failed, try $try of 5:" >&2
    cat "$folder/said" >&2
    [ "$try" -lt 5 ] || exit 1
    sleep "$try"
    try=$((try + 1))
done
hdiutil verify -quiet "$name.dmg"

for file in "$name.pkg" "$name.dmg"; do
    echo "Made $file"
    shasum -a 256 "$file" | sed 's/^\([0-9a-f]*\).*/SHA-256: \1/'
done
