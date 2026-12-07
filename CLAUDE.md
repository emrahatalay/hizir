# Hızır: project notes

An IDM-like, cross-platform download manager. Source specification: `hizir-prompt.md`
(outside the project); approved plan: `docs/PLAN.md`.

## Rules

- The package manager is **bun** (`bun install`, `bun run …`, `bunx`). Do not use npm.
- Code comments and error messages are in **English**. User-facing text goes through i18n
  (`app/src/lib/i18n/{en,tr}.ts`, on the Rust side `app/src-tauri/src/i18n.rs`). New text means adding it in both languages.
- The UI supports light and dark themes together: give colors only through `tokens.css` variables.
- Architecture: hexagonal. `hizir-core` knows no I/O; adapters live in `hizir-infra`, wiring in `app/src-tauri/src/composition.rs`.
- UI follows Atomic Design: `atoms → molecules → organisms → templates → pages`.
- When Rust types change, regenerate the TS types: `cargo test -p hizir-core --features ts` and
  `cargo test -p hizir-desktop --features ts` (IPC types of the desktop crate). CI fails on stale bindings.
- Before finishing: `scripts/check.sh` (fmt check, TS types, clippy, tests, `bun run check/lint/test`,
  matching versions); `scripts/check.sh --fix` formats first.
- Shared dependency versions live in the root `[workspace.dependencies]`; set the app version with
  `scripts/version.sh X.Y.Z` (Cargo, `package.json`, `tauri.conf.json`, extension manifest).
- `unsafe` is forbidden; the only exception is `power.rs` (App Nap), with a SAFETY comment.

## Decision log

| Decision | Why |
|---|---|
| reqwest `http1_only` | HTTP/2 multiplexes all segments over one TCP connection, losing the benefit of parallel connections. |
| Single writer task + `pwrite`, preallocation | No merge step, disk order is preserved, memory is independent of file size. |
| Central 250 ms tick, checkpoint in one transaction on the next tick | Constant IPC and SQLite load; the snapshot → fsync → persist order prevents data loss. |
| `release` no longer resets `fetched`; a retry without Range starts from 0 | Fixed in-flight queues being re-requested and corrupting the file. |
| mimalloc removed | No speed gain, 2.5× the memory. |
| Write buffers come from a fixed-size per-download pool (128 KiB) | Allocating a new block on every flush fragmented memory; at 16 connections 38 → 30 MB, same speed. `malloc_zone_pressure_relief` was tried, no effect. |
| SQLite on its own thread, WAL + `synchronous=NORMAL`, `user_version` migrations | The async runtime is not blocked; simple and robust. |
| `QueueWindow` camelCase | TS types consistent with the other settings fields. |
| The window is destroyed on close; `--hidden` starts tray only | Memory target (≤20 MB in the background, measured 16 MB). Verified that all WebKit processes exit on close. |
| No `will-change` in the list, no transition animation on progress bars | Every row as its own layer plus a 200 ms animation every 250 ms kept the GPU process constantly busy. |
| Browser bridge: native host + 127.0.0.1 TCP + `ipc.json` token (0600) | Platform-independent; processes other than the extension and DNS rebinding cannot add requests. |
| Native host is lib + bin, the protocol lives there | The desktop app uses the same types; no separate protocol crate needed. |
| Extension ID pinned by the manifest `key` (`njkdkdnhfapbopeapdcakklgdbpcdnfn`) | The host manifest's `allowed_origins` can be written ahead of time. Store IDs must be added to `install.rs`. |
| One extension source for both browser families: `background` contains both `service_worker` and `scripts`; `extension/build.mjs` writes per-family copies for release | Loads unpacked in either browser as is. Store uploads must not carry the other family's keys (Chrome Web Store rejects `webRequestBlocking`). Gecko ID `hizir@hizir.app`. |
| Given-back URLs in `storage.session`, download-bubble timer backed by a 30 s `chrome.alarms` | A Chromium service worker can stop between handing a download back and `onCreated`, losing in-memory state. |
| On Firefox/Zen downloads are cut at the headers stage with blocking `webRequest`; on Chromium `downloads.setUiOptions` | So the browser's download panel doesn't open and show "cancelled". Chromium MV3 has no blocking; JS-triggered downloads (blob) stay in the browser. |
| Separate Gecko host manifest (`allowed_extensions`), written to the Mozilla folder | Firefox's documented path. Zen 1.25b (macOS) reads this folder; download capture with a temporarily loaded extension verified by hand (2026-12-05). |
| Sidecar only via `tauri.bundle.conf.json` | `externalBin` requires the file to exist on normal `cargo build/test`; keep CI from breaking. |
| npm Tauri packages pinned to the crate versions (`api ~2.12`, `plugin-dialog ~2.8`) | The Tauri CLI refuses to build with mismatched minor versions. |
| Media: a choice becomes ordinary engine downloads, merging happens afterwards (`MediaService`, `media_jobs`) | Streams also get parallel connections, pause/resume and speed limits; merging survives restarts. |
| HLS/DASH go to `SegmentedFetcher` via fake schemes (`hls+https`, `dash+https`) | Segments form one virtual file; once sizes are learned by parallel probes (16 concurrent), Ranges are mapped to pieces. If sizes are unknown, it downloads sequentially. |
| `yt-dlp` only resolves, never downloads; `ffmpeg -c copy` merges; both come from the system (`ToolFinder`) | Hızır's multi-connection engine is used, the bundle stays small, tools update separately. googlevideo supports Range (206 verified). |
| Instagram videos are resolved from the post address (`/p/`, `/reel/`, story) with yt-dlp; pieces seen on the network are not offered | Instagram plays audio and video separately in `bytestart`/`byteend` pieces; there is no single file, and the list grew as the video played. |
| The in-page button links an Instagram video to its post: the surrounding grid tile, else the nearest container linking to exactly one post, else the address bar | Taking the address bar or the first nearby link picked neighbouring posts (e.g. a photo), and yt-dlp reported "No video formats found". `/reels/audio/` links are not posts. |
| Browser cookies reach yt-dlp through a temporary Netscape file (0600, `--cookies`) | Instagram and age-restricted videos need a session; cookies on the command line could be read by other processes. |
| YouTube audio choice: stereo AAC/Opus, `-drc` and 5.1/AC-3 last | In the real format list, "highest bitrate" picked 5.1 or E-AC-3. |
| Media pieces shown as one row via `DownloadGroup`; the group is cleared after merging | The user doesn't see `.partN` files; the row shows total size/speed and "Merging" once all are done. Grouping is in the UI (`items`); the engine downloads pieces separately. |
| No "completed" notification for media pieces (`*.partN.ext`) | The user is notified only for the merged file; a piece failure is still reported. |
| Info and progress windows (IDM style) are small windows of the same frontend; the page is set via `initialization_script` with `__HIZIR_ROUTE__` | Putting a hash in the URL is unreliable with `WebviewUrl::App`; one bundle, no separate entry point. Windows are destroyed on close. |
| `TauriSink::is_active` while any window is open | The progress window must get live data even with the main window closed. |
| Progress window: Windows 11-style speed graph (x = progress, y = speed) + compact mode; the choice lives in `localStorage`, the window is sized with `resize_window` | As in the copy dialog, speed changes are visible at a glance; compact mode shows only name, percent, speed and bar. The graph is drawn from when the window opens (no history kept). |
| Dark theme is neutral gray (VS Code: `#1e1e1e`, `#252526`, `#3c3c3c`, text `#cccccc`) | The user did not want a blue-tinted dark theme. |
| Accent color indigo: `#4F46E5` in light, `#818CF8` in dark (including the icon, extension buttons, drag icon) | More corporate than teal, fits open-source tools; the user picked it from three options (2026-12-05). Background grays stay neutral. |
| Progress details are pulled via `Engine::details` (500 ms), not through the event stream | The connection/segment view is only needed for an open progress window; tick and IPC load don't grow. |
| "When done" actions and per-download speed limits are in memory only (`AfterDoneTable`) | Like IDM, specific to this run; they don't apply to media pieces (`.partN`). |
| Queues in `Settings.queues`, main queue id 0 (formerly `max_concurrent`/`queue_window`); `queue` column on downloads (migration 4) | Moved to multiple queues without breaking old settings; the scheduler evaluates each queue with its own window and slots. |
| `dragDropEnabled: false` on the main window, dragging out via `tauri-plugin-drag` | Tauri's file drop capture blocked HTML5 drag and drop (dropping links). |
| Link picker and site grabber share the same `LinkOffer` + `links-N` window | Whether from the extension or a crawl, selection, filtering and adding live in one place. |
| Hourly quota: when the quota is used up, the shared limiter drops to 1 KB/s (not zero) | A sleeping worker would not wake when the hour ends; connections don't drop either. The hour starts with the first byte. |
| Site logins are added at request time via `Settings::headers_for`; a download's own `Authorization` wins | No passwords in records; when a login changes, old downloads continue with the new credentials. |
| The site grabber reads HTML with its own small parser (`href`/`src`, `<base>`) | No extra dependency; JavaScript-generated links are not seen (the extension's "Download all" sees them). |
| `productName` "Hizir" on Linux, NSIS only on Windows (`tauri.{linux,windows}.conf.json`) | deb/rpm package names don't accept "ı"; WiX/MSI can't write "ı" with code page 1252. |
| Launch at login via `tauri-plugin-autostart` (macOS LaunchAgent, `--hidden`); the state lives in the OS, not in settings | If the user turns it off in system settings, the UI still shows it correctly. |
| `src/dev/mock.ts` for development in the browser | Loaded only in DEV or with `VITE_MOCK_IPC` and outside Tauri; never in the production bundle. |
| Automatic updates via `tauri-plugin-updater`, from Rust only (`update.rs`); GitHub `releases/latest/download/latest.json`, `requireSignedVersion` | No extra server, no JS permission needed. Installs when no download is running and the window is closed, or when the user asks; the engine is shut down first, then the app restarts. |
| Single instance: `instance.lock` (`File::try_lock`) in the app, `launch.lock` around `launch_app()` in the native host; a second start sends `Show` and exits | Two processes on one `hizir.db` would resume the same downloads into the same files. The lock is released just before an update's `app.restart()`, whose new process starts before the old exits. |
| Unfinished downloads are written to `<name>.hizir`, reserved with `create_new`, renamed after verification | No name races between concurrent downloads; previewers, antivirus and cloud sync never see a half file under its real name. Pre-0.1.7 partials are renamed once on first start (`flag:partial_files_v1`), never by guessing later. |
| `sanitize` bounds names to 200 bytes (extension kept) and prefixes Windows device names with `_` | Long URL names failed with `ENAMETOOLONG`; `aux.txt` cannot exist on Windows. Leaves room for `.hizir`, `.partN` and ` (N)`. |
| Site login passwords in the OS credential store (`CredentialStore`; Keychain, DPAPI, Secret Service or a 0600 file), `has_password` in settings | No passwords in SQLite or sent to the WebView. The keychain is read only when a download needs the login, not at start: an unsigned app is asked for keychain access again after each update. |
| A site login matches its host only; `*.example.com` adds subdomains | Credentials were sent to every subdomain (`user-upload.example.com`) of a plain `example.com`. |
| A failed merge keeps its `media_jobs` row (`error`) and sets `DownloadGroup.merge_error`; "Combine again" retries | The row used to stay on "Combining" forever and the user could not retry after installing ffmpeg. |
| HLS/DASH: more than 600 segments without byte ranges skip size probes and stream with 6 segments prefetched | Thousands of probes delayed the start and drew 429s. Such a stream has no size: one connection, no resume. |
| Proxy, per-host limit, tray language and capture apply without restart; turning capture off keeps the native host registered | `HttpFetcher` swaps its client, `HostLimiter` reads the limit per acquire. The extension still needs the host for the media button. |
| Opening and revealing files go through `open_download`/`reveal_download` by id; dialog windows get a smaller capability | The WebView could open any path (`opener:allow-open-path: **`). |
| Virus scans: at most 2 at a time, 120 s timeout, child killed on timeout | Every finished file started an unbounded thread waiting forever. |
| Site grabber: 4 pages at a time, `grab-progress` events, `cancel_grab` | One 3 minute blocking call that kept running after the dialog closed. |
| `App.svelte` imports pages lazily; the download store loads only in the main and progress windows | Small dialog windows open without the main window's code. |
| `createUpdaterArtifacts` only in `tauri.bundle.conf.json` | Without the signing key (`TAURI_SIGNING_PRIVATE_KEY`) the build fails; keep normal builds and CI unaffected. |

## Known gaps

- The clipboard is not watched automatically (paste / Cmd+V only).
- No Windows efficiency mode, no slow-mirror elimination.
- After the app restarts, hash verification reads the file from the start.
- Proxy changes apply to new connections; running downloads keep their old connection until they reconnect.
- On Firefox/Zen the extension is loaded temporarily for now; a permanent install needs AMO signing. Downloads started with POST cannot be replayed in the app.
- No automated browser test for the extension's download capture (verified by hand in Zen).
- `ipc.json` is left behind when the app is killed by a signal (harmless: if the host can't connect, it restarts the app).
- Media: only the first DASH Period is read; for multi-language audio the default/first track is chosen; no subtitles.
- Instagram resolution (post address + cookies → yt-dlp) verified by hand on real Instagram in 0.1.5 (2026-12-05); there is no automated test against Instagram.
- No automated browser test for the in-page media button; the real YouTube chain is verified only by an
  `#[ignore]` test (`cargo test -p hizir-testkit --test media youtube -- --ignored`).
- Long HLS/DASH streams (more than 600 segments without byte ranges) download over one connection and restart from the beginning after a pause.
- Single instance, `.hizir` partial files, keychain logins (macOS Keychain verified only by unit tests with a memory store; Windows DPAPI and Linux Secret Service untried), live settings and the split extension builds are not tried by hand in the real app.
- Info/progress windows not tried by hand in the real app (verified in the browser preview with the mock); every open window is a separate WebKit content process.
- Link bar, link table, queues, categories, drag and drop (in and out), download all, quota, site login, virus scan and site grabber are verified only in the browser preview (mock) and by unit/integration tests; not tried by hand in the real app or the extension.
- On Linux without `secret-tool` site login passwords fall back to `credentials.json` (0600) in the data folder.
- When the quota is used up, downloads don't stop completely, they continue at 1 KB/s; the hour window resets when the app restarts.
- The site grabber stops after 3 min in total; it ignores `robots.txt`.
- The virus scanner's result is judged only by the exit code.
- The macOS DMG step needs Finder automation permission; `bun run bundle:app` produces only the `.app`.
- Updates: on Linux only the AppImage updates itself (deb/rpm not supported, stated in settings); disabled in development builds. On Windows the `hizir-native-host` kept open by the browser may lock the NSIS install. On macOS Apple Silicon verified by hand: 0.1.2 → 0.1.3 with "Install and restart" and 0.1.4 → 0.1.5 (2026-12-05). Windows, Linux and the automatic (idle) install not tried. On macOS an unsigned app may be asked for system permissions again after an update.
