#!/bin/sh
set -eu
cargo build --locked --release --workspace
out=target/packages
mkdir -p "$out"

package_licenses() {
  mkdir -p "$1"
  cp LICENSE "$1/LICENSE"
  cp licenses/gpui-kit-APACHE licenses/lucide-ISC "$1/"
}

case "$(uname -s)" in
Darwin)
  # A running app can still have executable pages mapped from the previous
  # bundle. Copy and sign only in a fresh directory on the same filesystem.
  work=$(mktemp -d "$out/.macos-build.XXXXXX")
  stage="$work/macos"
  published="$out/macos"
  previous="$work/previous"
  publish_lock="$out/.macos-publish"
  publishing=false
  cleanup_macos() {
    if [ "$publishing" = true ]; then
      if [ -d "$previous" ] && [ ! -e "$published" ]; then
        if ! mv "$previous" "$published"; then
          rmdir "$publish_lock"
          printf 'Previous app is available at %s\n' "$previous" >&2
          return 1
        fi
      fi
      rmdir "$publish_lock"
    fi
    rm -rf "$work"
  }
  trap cleanup_macos EXIT
  trap 'exit 1' HUP INT TERM

  app="$stage/ClamAV UI.app"
  mkdir -p "$app/Contents/MacOS"
  cp target/release/clamd-ui "$app/Contents/MacOS/"
  cp scripts/Info.plist "$app/Contents/"
  package_licenses "$stage/Licenses"
  helper_root="$work/helper"
  mkdir "$helper_root"
  cp target/release/clamd-ui-rustinel "$helper_root/"
  codesign --force --options runtime --sign "${APPLE_SIGNING_IDENTITY:--}" "$helper_root/clamd-ui-rustinel"
  pkgbuild --root "$helper_root" --ownership recommended --install-location /Library/PrivilegedHelperTools \
    --identifier org.clamdui.rustinel --version "$(date -u +%Y%m%d%H%M)" "$stage/Rustinel Controls.pkg"
  codesign --force --options runtime --sign "${APPLE_SIGNING_IDENTITY:--}" "$app"
  codesign --verify --strict "$app"
  dmg="ClamAV-UI-$(uname -m).dmg"
  hdiutil create -format UDZO -volname "ClamAV UI" -srcfolder "$stage" "$work/$dmg"
  if [ -n "${NOTARY_PROFILE:-}" ]; then
    xcrun notarytool submit "$work/$dmg" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$work/$dmg"
  fi
  (cd "$work" && shasum -a 256 "$dmg" > "$dmg.sha256")

  if ! mkdir "$publish_lock"; then
    printf 'Could not reserve %s to publish the macOS build.\n' "$publish_lock" >&2
    exit 1
  fi
  publishing=true
  if [ -e "$published" ]; then
    mv "$published" "$previous"
  fi
  mv "$stage" "$published"
  mv -f "$work/$dmg" "$out/$dmg"
  mv -f "$work/$dmg.sha256" "$out/$dmg.sha256"
  ;;
Linux)
  mkdir -p "$out/linux/bin" "$out/linux/share/applications"
  cp target/release/clamd-ui "$out/linux/bin/"
  mkdir -p "$out/linux/libexec"
  cp target/release/clamd-ui-rustinel "$out/linux/libexec/"
  cp scripts/clamd-ui.desktop "$out/linux/share/applications/"
  package_licenses "$out/linux/share/doc/clamd-ui"
  tar -C "$out/linux" -czf "$out/clamd-ui-linux-$(uname -m).tar.gz" .
  (cd "$out" && sha256sum "clamd-ui-linux-$(uname -m).tar.gz" > "clamd-ui-linux-$(uname -m).tar.gz.sha256")
  ;;
esac
