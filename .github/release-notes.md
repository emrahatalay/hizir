## Download

| Platform | File |
|---|---|
| Windows (x64) | `hizir-*-windows-x64-setup.exe` |
| macOS Apple Silicon (M1–M4) | `hizir-*-macos-arm64.dmg` |
| macOS Intel | `hizir-*-macos-x64.dmg` |
| Linux (x64) | `hizir-*-linux-x64.AppImage`, `.deb` or `.rpm` |
| Browser extension | `hizir-extension-chrome-*.zip` (Chrome, Edge, Brave, Vivaldi, Arc), `hizir-extension-firefox-*.zip` (Firefox, Zen) |

Download only the file for your platform. The `.app.tar.gz`, `.sig` and `latest.json` files are
for automatic updates; the app fetches them itself.

**Automatic updates:** from 0.1.2 on, Hızır updates itself (Settings → Updates). It installs a
new version while nothing is downloading and the window is closed. On Linux only the AppImage
updates itself; `.deb` and `.rpm` users install new versions by hand. Coming from 0.1.1 or
earlier, install this version by hand once.

**The builds are not code-signed yet.**

- **macOS:** if the system says the app is damaged or from an unidentified developer, move it to
  Applications and run `xattr -dr com.apple.quarantine /Applications/Hızır.app`, or right-click → Open.
- **Windows:** SmartScreen may warn; choose *More info → Run anyway*.

Video downloads need `yt-dlp` and `ffmpeg` installed on your system. See the
[README](https://github.com/emrahatalay/hizir#browser-extension) for the browser extension setup.
