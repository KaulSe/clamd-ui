cask "clamd-ui" do
  version "0.3.0"
  sha256 "63e8f73badf2142aef4d86e4035cd84617360c4940c183893ca599d4e0aa74f4"

  url "https://github.com/KaulSe/clamd-ui/releases/download/v#{version}/ClamAV-UI-arm64.dmg"
  name "ClamAV UI"
  desc "Desktop interface for the local ClamAV scanner"
  homepage "https://github.com/KaulSe/clamd-ui"

  depends_on :macos
  depends_on arch: :arm64
  depends_on formula: "clamav"

  app "ClamAV UI.app"
end
