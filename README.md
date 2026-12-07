<div align="center">

<img src="app/src-tauri/icons/128x128@2x.png" width="96" alt="Hızır download manager logo">

# Hızır: fast, open source download manager

**A free, cross-platform download accelerator for Windows, macOS and Linux, and an open source alternative to Internet Download Manager (IDM).**
Built with Rust, Tauri 2 and Svelte 5.

[![CI](https://github.com/emrahatalay/hizir/actions/workflows/ci.yml/badge.svg)](https://github.com/emrahatalay/hizir/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/emrahatalay/hizir)](https://github.com/emrahatalay/hizir/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-4F46E5.svg)](LICENSE)
![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-informational)
![Rust](https://img.shields.io/badge/Rust-1.90%2B-orange?logo=rust)
![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri)

English · [Türkçe](README.tr.md) · [Project page](https://eatalay.dev/en/projects/hizir)

<img src="docs/screenshots/main.png" alt="Hızır download manager main window with download list, categories, queues and hourly quota" width="860">

</div>

Hızır speeds up downloads by splitting each file into segments and fetching them over several
parallel connections. It resumes broken downloads, captures downloads from your browser, grabs
videos (HLS, DASH, YouTube through yt-dlp), and schedules queues. The Windows and macOS installers
are 5–8 MB, it uses around 16 MB of memory in the background, and never needs a merge step: every segment is
written straight to its place in the file.

## Features

**Download engine**
- **Multi-connection downloads** with adaptive connection count (up to 32): starts at 4 and adds
  connections while speed grows. When a server answers 429/503 it halves them.
- **Dynamic segmentation:** a connection that finishes early splits the largest remaining part.
- **Pause, resume and crash safety:** batched SQLite checkpoints, so a crash or power cut loses
  nothing. Resume works after restarts too.
- **Mirrors**, SHA-256 / MD5 verification while downloading, per-host connection limits, proxy
  (HTTP / SOCKS5).
- **Speed limiter**, global or per download, and an **hourly download quota**.

**Browser integration**
- One **browser extension** for Chrome, Edge, Brave, Vivaldi, Arc, Firefox and Zen. It captures
  downloads with their cookies, referrer and user agent.
- **Download all links**: send every link on a page, or only those in a selection, to a link
  picker with filters.
- **Video downloader**: a button on `<video>` / `<audio>` players lists qualities. Supports HLS
  (`.m3u8`), DASH (`.mpd`) and YouTube via `yt-dlp`. Tracks are merged with `ffmpeg -c copy`,
  with no re-encoding.

**IDM-style interface**
- **Progress window** with a Windows 11 style speed graph, a per-connection segment bar and a
  connection table, a compact mode, and when-done actions (open, reveal, sound, shut down).
- **Table view** with sortable columns, a sidebar for status, categories and queues,
  multi-select, a context menu, keyboard shortcuts and **drag and drop** (both into and out of
  the window).
- **Queues and scheduler**: as many queues as you like, each with its own concurrency and a
  weekday time window.
- **Custom categories** by file extension or site, each with its own folder.
- **Site grabber**: crawls a website to a chosen depth and lets you choose which files to download.
- **Site logins** (HTTP Basic per site) and a **virus scan** after each download with the
  scanner of your choice.
- Light and dark theme, English and Turkish.

<p align="center">
  <img src="docs/screenshots/progress.png" alt="Download progress window with speed graph, segment bar and per-connection table" width="380">
  &nbsp;
  <img src="docs/screenshots/links.png" alt="Link picker: download all links from a web page" width="440">
</p>

## Download

Get the latest installers from **[Releases](https://github.com/emrahatalay/hizir/releases/latest)**:

| Platform | File |
|---|---|
| Windows 10/11 (x64) | `hizir-<version>-windows-x64-setup.exe` |
| macOS Apple Silicon | `hizir-<version>-macos-arm64.dmg` |
| macOS Intel | `hizir-<version>-macos-x64.dmg` |
| Linux (x64) | `.AppImage`, `.deb` or `.rpm` |
| Browser extension | `hizir-extension-chrome-<version>.zip`, `hizir-extension-firefox-<version>.zip` |

The builds are not code-signed yet. On macOS, if the app is reported as damaged, run
`xattr -dr com.apple.quarantine /Applications/Hızır.app`. On Windows, choose
*More info → Run anyway* in SmartScreen. Turn on **Start Hızır at login** in Settings to keep
it running in the tray.

## Build from source

```bash
git clone https://github.com/emrahatalay/hizir.git
```

```bash
cd hizir/app && bun install && bun run bundle
```

Requirements: Rust 1.90+, [Bun](https://bun.sh) and the [Tauri prerequisites](https://tauri.app/start/prerequisites/)
for your platform. On Linux:
`libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev`.
On macOS, `bun run bundle:app` builds only the `.app` (the DMG step needs Finder automation permission).

Video downloads use tools from your system: `brew install yt-dlp ffmpeg` (or
`winget install yt-dlp ffmpeg`, or your Linux package manager).

### Browser extension

- **Chromium browsers:** open `chrome://extensions`, turn on Developer mode, choose
  **Load unpacked** and select `extension/`.
- **Firefox / Zen:** open `about:debugging#/runtime/this-firefox`, choose
  **Load Temporary Add-on** and select `extension/manifest.json`. A temporary add-on is removed
  when the browser closes; a permanent install needs a Mozilla-signed build, which is planned.

`extension/` loads in both families as is (each browser warns about the other's permission).
`bun extension/build.mjs` writes store-ready copies to `dist/extension/{chrome,firefox}`.

The app registers its native messaging host for installed browsers on every start
(`hizir-native-host --install` does it by hand).

## Development

```bash
cd app && bun tauri dev
```

| Command | What it does |
|---|---|
| `cargo test --workspace` | Unit and end-to-end tests against a local Range server |
| `cargo clippy --workspace --all-targets -- -D warnings` | Lint |
| `bun run check && bun run lint && bun run test` (in `app`) | Svelte type check, ESLint + Prettier, Vitest |
| `cargo test -p hizir-core --features ts` | Regenerates TypeScript types from Rust |
| `cargo run --release -p hizir-cli -- get <url> -c 8` | Headless download (benchmarks, debugging) |

`bun run dev` outside Tauri loads a mock IPC layer with sample downloads, so the UI can be
developed in a normal browser.

## Architecture

Hexagonal: `hizir-core` holds the domain, the ports (traits) and the engine, and knows no I/O.
`hizir-infra` implements the ports: reqwest HTTP, SQLite, positional file writes, token bucket.
The Tauri app is the composition root. The UI follows Atomic Design. Adding a protocol means
implementing one `Fetcher` trait. The original plan is in [docs/PLAN.md](docs/PLAN.md) (Turkish), more detail in the
[Turkish README](README.tr.md#mimari); benchmarks are in [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

```
extension (MV3) ─ native messaging ─▶ hizir-native-host ─ 127.0.0.1 + token ─▶ app/src-tauri
                                                                              │
                                    hizir-infra (adapters) ──implements──▶ hizir-core (engine)
```

## Memory measurement

Target: at most 20 MB in the background and 80 MB with the window open (app process). On macOS,
RSS also counts shared framework pages, so `phys_footprint` is used; it matches the "Memory"
column in Activity Monitor:

```bash
cd app && bun tauri build --no-bundle && cd ..
```

```bash
./target/release/hizir-desktop --hidden &
```

```bash
sleep 8 && footprint -p $(pgrep -x hizir-desktop) | grep Footprint
```

Start it without `--hidden` to measure with the window open. WebKit's separate processes
(`com.apple.WebKit.WebContent`, `.GPU`, `.Networking`) are listed separately; closing the window
destroys the WebView instead of hiding it. On Linux use `smem -P hizir` (PSS), on Windows the
"Memory (private working set)" column in Task Manager. Results are in
[docs/BENCHMARKS.md](docs/BENCHMARKS.md).

## Contributing

Issues and pull requests are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md). To report a
security problem, follow [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE). Downloading copyrighted content may be against a site's terms of use; you are
responsible for how you use what you download. DRM-protected streams are not supported.
