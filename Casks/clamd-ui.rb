cask "clamd-ui" do
  version "0.1.0"
  sha256 "1672090b25157ddda48348b44c24fabf3a923a5558807a4a3637df2101aaac70"

  url "https://github.com/KaulSe/clamd-ui/releases/download/v#{version}/ClamAV-UI-arm64.dmg"
  name "ClamAV UI"
  desc "Desktop interface for the local ClamAV scanner"
  homepage "https://github.com/KaulSe/clamd-ui"

  depends_on :macos
  depends_on arch: :arm64
  depends_on formula: "clamav"

  app "ClamAV UI.app"
end
