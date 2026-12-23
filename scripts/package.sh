#!/bin/sh
set -eu
cargo build --locked --release
out=target/packages
mkdir -p "$out"

package_licenses() {
  mkdir -p "$1"
  cp LICENSE "$1/LICENSE"
  cp vendor/xattr/LICENSE-MIT "$1/xattr-MIT"
  cp vendor/xattr/LICENSE-APACHE "$1/xattr-APACHE"
}

case "$(uname -s)" in
Darwin)
  stage="$out/macos"
  app="$stage/ClamAV UI.app"
  mkdir -p "$app/Contents/MacOS"
  cp target/release/clamd-ui "$app/Contents/MacOS/"
  cp scripts/Info.plist "$app/Contents/"
  package_licenses "$stage/Licenses"
  codesign --force --options runtime --sign "${APPLE_SIGNING_IDENTITY:--}" "$app"
  hdiutil create -ov -format UDZO -volname "ClamAV UI" -srcfolder "$stage" "$out/ClamAV-UI-$(uname -m).dmg"
  if [ -n "${NOTARY_PROFILE:-}" ]; then
    xcrun notarytool submit "$out/ClamAV-UI-$(uname -m).dmg" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$out/ClamAV-UI-$(uname -m).dmg"
  fi
  (cd "$out" && shasum -a 256 "ClamAV-UI-$(uname -m).dmg" > "ClamAV-UI-$(uname -m).dmg.sha256")
  ;;
Linux)
  mkdir -p "$out/linux/bin" "$out/linux/share/applications"
  cp target/release/clamd-ui "$out/linux/bin/"
  cp scripts/clamd-ui.desktop "$out/linux/share/applications/"
  package_licenses "$out/linux/share/doc/clamd-ui"
  tar -C "$out/linux" -czf "$out/clamd-ui-linux-$(uname -m).tar.gz" .
  (cd "$out" && sha256sum "clamd-ui-linux-$(uname -m).tar.gz" > "clamd-ui-linux-$(uname -m).tar.gz.sha256")
  ;;
esac
