#!/bin/bash
# Builds Bracefly for macOS and wraps it into target/Bracefly.app, signed ad hoc,
# so that it starts from the Finder like other programs. It installs nothing.
# BRACEFLY_BUNDLE_ID gives the app of a release the identifier under which macOS
# knows it.

set -eu
cd "$(dirname "$0")/.."
# rustup has the version of Rust that the project pins. Another cargo, such as
# Homebrew's, can stand before that of rustup on the PATH.
if command -v rustup >/dev/null; then
    cargo=$(rustup which cargo)
    PATH=${cargo%/*}:$PATH
fi
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
cargo build --release --locked -p bracefly --target-dir target
app=target/Bracefly.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/bracefly "$app/Contents/MacOS/bracefly"
identifier=${BRACEFLY_BUNDLE_ID:-local.bracefly}
sed -e "s/@VERSION@/$version/g" -e "s/local\.bracefly/$identifier/g" \
    crates/bracefly/macos/Info.plist >"$app/Contents/Info.plist"
cp -R crates/bracefly/macos/de.lproj "$app/Contents/Resources/"
cp assets/icon/bracefly.icns "$app/Contents/Resources/"
codesign --force --sign - "$app"
echo "Built $app, version $version."
