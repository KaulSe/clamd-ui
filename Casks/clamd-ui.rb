cask "clamd-ui" do
  version "0.5.0"
  sha256 "23b6a308f66cb95d6b0684fe2f8b6c1f01d1fb873f784799161185447413dd33"

  url "https://github.com/KaulSe/clamd-ui/releases/download/v#{version}/ClamAV-UI-arm64.dmg"
  name "Harbor"
  desc "Desktop ClamAV scanning and optional Rustinel monitoring"
  homepage "https://github.com/KaulSe/clamd-ui"

  depends_on :macos
  depends_on arch: :arm64
  depends_on formula: "clamav"

  app "ClamAV UI.app"
end
