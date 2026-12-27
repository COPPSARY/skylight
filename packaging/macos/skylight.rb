# Published to COPPSARY/homebrew-tap by COPPSARY/skylight, from packaging/macos/skylight.rb.
# Change it there.
cask "skylight" do
  version "@VERSION@"
  sha256 "@SHA256_MACOS@"

  url "https://github.com/COPPSARY/skylight/releases/download/v#{version}/skylight-macos.dmg"
  name "Skylight"
  desc "Island for the top of the desktop"
  homepage "https://github.com/COPPSARY/skylight"

  # The island can also update itself.
  auto_updates true
  depends_on macos: :ventura

  app "Skylight.app"
  binary "#{appdir}/Skylight.app/Contents/MacOS/sky"

  # An upgrade or reinstall runs this too, and must leave the AI tools connected. Only
  # the command line of Homebrew, which runs the script, tells them apart. An island that
  # never ran added nothing. Until the user allows it, macOS stops it when it is run,
  # which must not stop the uninstall.
  uninstall quit:   "com.coppsary.skylight",
            script: {
              executable: "/bin/sh",
              args:       [
                "-c",
                <<~SH,
                  case "$(ps -ww -o command= -p $PPID)" in
                  *"brew.rb uninstall "*)
                    [ ! -d "$HOME/Library/Application Support/Skylight" ] || "$0" --disconnect ||
                      echo "Skylight may still have entries in the settings of your AI tools." ;;
                  esac
                SH
                "#{appdir}/Skylight.app/Contents/MacOS/skylight",
              ],
            }

  zap trash: [
    "~/Library/Application Support/Skylight",
    "~/Library/Caches/Skylight",
  ]

  caveats <<~EOS
    Apple has not checked Skylight, so macOS stops it the first time you open it.
    Then open System Settings, Privacy & Security, and click Open Anyway.
  EOS
end
