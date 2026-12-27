cask "clamd-ui" do
  version "0.2.0"
  sha256 "b193af169be2197db9bc0de6f5bfb85dad9d1bf4677d7fb14890707d7ab0192c"

  url "https://github.com/KaulSe/clamd-ui/releases/download/v#{version}/ClamAV-UI-arm64.dmg"
  name "ClamAV UI"
  desc "Desktop interface for the local ClamAV scanner"
  homepage "https://github.com/KaulSe/clamd-ui"

  depends_on :macos
  depends_on arch: :arm64
  depends_on formula: "clamav"

  app "ClamAV UI.app"
end
