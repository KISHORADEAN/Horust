# Template for KISHORADEAN/homebrew-tap (Casks/horust.rb).
# Update `version` and `sha256` from Horust-<version>-macos-universal.dmg.sha256 on release.
cask "horust" do
  version "0.3.1"
  sha256 "REPLACE_WITH_DMG_SHA256"

  url "https://github.com/KISHORADEAN/Horust/releases/download/v#{version}/Horust-#{version}-macos-universal.dmg"
  name "Horust"
  desc "Unofficial desktop manga reader and local MCP server"
  homepage "https://github.com/KISHORADEAN/Horust"

  depends_on macos: ">= :big_sur"

  app "Horust.app"
  binary "#{appdir}/Horust.app/Contents/MacOS/horust-mcp"

  caveats <<~EOS
    Horust is ad-hoc signed and not Apple-notarized yet.
    If macOS Gatekeeper blocks the app on first launch:
      1. Open System Settings -> Privacy & Security.
      2. Scroll to the Security section and click "Open Anyway" next to Horust.
  EOS
end
