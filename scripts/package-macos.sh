#!/bin/sh
# shellcheck disable=SC2086 # $OPTS is empty or two arguments
# Universal .pkg: the app, a LaunchAgent that starts it at login, and a postinstall.
# Set APP_SIGN_ID / PKG_SIGN_ID (Developer ID) to sign; otherwise the app is ad-hoc signed and the pkg unsigned.
set -eu
R=$(cd "$(dirname "$0")/.." && pwd); V=$(sed -n 's/.*"version": "\([^"]*\)".*/\1/p' "$R/src-tauri/tauri.conf.json")
APP="$R/src-tauri/target/universal-apple-darwin/release/bundle/macos/Travelmate Desktop.app"
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
mkdir -p "$W/root/Applications" "$W/root/Library/LaunchAgents" "$R/dist"
ditto "$APP" "$W/root/Applications/Travelmate Desktop.app"
A="$W/root/Applications/Travelmate Desktop.app"
# hardened runtime only with a real identity: ad-hoc code has no Team ID and could not load libucode
OPTS=${APP_SIGN_ID:+--options runtime}
# nested binaries first, then the app, so the seal covers them
for f in "$A"/Contents/Resources/resources/ucode/*; do codesign --force $OPTS -s "${APP_SIGN_ID:--}" "$f"; done
codesign --force $OPTS -s "${APP_SIGN_ID:--}" "$A"
codesign --verify --deep --strict "$A"
U="$A/Contents/Resources/resources/ucode"
"$U/ucode" -L "$U/*.so" -e 'require("fs")' || { echo "bundled ucode does not run"; exit 1; }
cp "$R/packaging/macos/io.github.millertom.travelmate-desktop.plist" "$W/root/Library/LaunchAgents/"
pkgbuild --analyze --root "$W/root" "$W/c.plist" >/dev/null
plutil -replace 0.BundleIsRelocatable -bool NO "$W/c.plist"
pkgbuild --root "$W/root" --component-plist "$W/c.plist" --scripts "$R/packaging/macos/scripts" \
	--identifier io.github.millertom.travelmate-desktop --version $V --ownership recommended \
	${PKG_SIGN_ID:+--sign "$PKG_SIGN_ID"} "$R/dist/travelmate-desktop-$V-universal.pkg"
