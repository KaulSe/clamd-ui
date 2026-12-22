#!/bin/sh
set -eu
cargo build --locked --release
out=target/packages
mkdir -p "$out"
case "$(uname -s)" in
Darwin)
  app="$out/ClamAV UI.app"
  mkdir -p "$app/Contents/MacOS"
  cp target/release/clamd-ui "$app/Contents/MacOS/"
  cp scripts/Info.plist "$app/Contents/"
  codesign --force --options runtime --sign "${APPLE_SIGNING_IDENTITY:--}" "$app"
  hdiutil create -ov -format UDZO -srcfolder "$app" "$out/ClamAV-UI-$(uname -m).dmg"
  if [ -n "${NOTARY_PROFILE:-}" ]; then
    xcrun notarytool submit "$out/ClamAV-UI-$(uname -m).dmg" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$out/ClamAV-UI-$(uname -m).dmg"
  fi
  shasum -a 256 "$out/ClamAV-UI-$(uname -m).dmg" > "$out/ClamAV-UI-$(uname -m).dmg.sha256"
  ;;
Linux)
  mkdir -p "$out/linux/bin" "$out/linux/share/applications"
  cp target/release/clamd-ui "$out/linux/bin/"
  cp scripts/clamd-ui.desktop "$out/linux/share/applications/"
  tar -C "$out/linux" -czf "$out/clamd-ui-linux-$(uname -m).tar.gz" .
  sha256sum "$out/clamd-ui-linux-$(uname -m).tar.gz" > "$out/clamd-ui-linux-$(uname -m).tar.gz.sha256"
  ;;
esac
