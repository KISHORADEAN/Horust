# Rendered from the verified DMG by scripts/release.py.
cask "horust" do
  version "@VERSION@"
  sha256 "@DMG_SHA256@"

  url "https://github.com/KISHORADEAN/Horust/releases/download/v#{version}/Horust-macos-universal.dmg"
  name "Horust"
  desc "Desktop manga reader and local MCP server"
  homepage "https://github.com/KISHORADEAN/Horust"
  depends_on macos: ">= :big_sur"

  app "Horust.app"
  binary "#{appdir}/Horust.app/Contents/MacOS/horust", target: "horust"
  binary "#{appdir}/Horust.app/Contents/MacOS/horust-mcp"

  caveats "The app uses ad hoc signing. Apple has not notarized this build."
end
