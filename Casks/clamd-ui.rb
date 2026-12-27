cask "clamd-ui" do
  version "0.4.0"
  sha256 "b649e83957dc58804ffd19320ca4093e4ecb24e0f12de36e5647215807abddb7"

  url "https://github.com/KaulSe/clamd-ui/releases/download/v#{version}/ClamAV-UI-arm64.dmg"
  name "ClamAV UI"
  desc "Desktop interface for the local ClamAV scanner"
  homepage "https://github.com/KaulSe/clamd-ui"

  depends_on :macos
  depends_on arch: :arm64
  depends_on formula: "clamav"

  app "ClamAV UI.app"
end
