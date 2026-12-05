# Benchmarks

Machine: Apple Silicon Mac, macOS, release build. Server: `hizir-testserver` (separate process,
localhost). Client: `hizir get`. Memory is peak RSS from `/usr/bin/time -l`.

## 1 GiB, unlimited localhost

| Connections | Time | Throughput | Peak RSS (system alloc) | Peak RSS (mimalloc) |
|---|---|---|---|---|
| 1 | 0.72 s | ~1410 MiB/s | 14 MB | 34 MB |
| 8 | 0.39 s | ~2600 MiB/s | 43 MB | 105 MB |
| adaptive | 0.52 s | ~1990 MiB/s | – | 65 MB |

mimalloc gave no measurable speed gain and 2.5× the memory, so it was removed (spec §5).

## 1 GiB, server caps every connection at 20 MB/s

This mimics real servers that throttle per connection, which is where IDM-style
segmentation pays off.

| Connections | Time | Throughput | Peak RSS |
|---|---|---|---|
| 1 | 82.4 s | 12.4 MiB/s | 14 MB |
| fixed 8 | 10.2 s | 100.4 MiB/s | 26 MB |
| adaptive (max 32) | 10.4 s | 98.9 MiB/s | 31 MB |

Adaptive matches fixed 8 here: it starts at 4 and adds 2 connections every 2 s while speed
grows, so on a 10 s download the ramp-up costs about what the extra connections gain. On longer
downloads it keeps climbing past 8. Memory stays flat regardless of file size: no file is ever
buffered.

## Write buffers: pool + 128 KiB (2026-12-05)

1 GiB, server caps each connection at 20 MB/s, `peak memory footprint` from `/usr/bin/time -l`.

| Connections | Before (256 KiB, fresh buffer per flush) | Pool, 256 KiB | Pool, 128 KiB |
|---|---|---|---|
| 8 | 20.7 MB | 18.8 MB | 17.1 MB |
| 16 | 38.4 MB | 34.5 MB | 30.1 MB |

Throughput unchanged (unthrottled 1 GiB still ~0.4 s). What remains per connection is mostly
hyper's own read buffer (~416 KB each, not configurable through reqwest) plus allocator
overhead. Periodically calling `malloc_zone_pressure_relief` was tried and gave no reduction,
so it was not kept.

## Desktop app memory

macOS, Apple Silicon, release build, `phys_footprint` (method: [README](../README.md#memory-measurement)).

| State | App process | WebKit helper processes |
|---|---|---|
| Background (`--hidden`, tray only) | 16 MB | none |
| Window open, 6 downloads listed | 39 MB | GPU 35 MB, WebContent 71 MB, Networking 6 MB |

Both are inside the spec targets (≤20 MB background, ≤80 MB with the window). Closing the
window destroys the WebView, and all WebKit helper processes (GPU, WebContent, Networking,
AutoFill, ThemeWidget) exit with it (checked in Activity Monitor, 2026-12-05). The background
figure comes from a `--hidden` start; the app process footprint after closing a window that
was open has not been measured separately.

## Reproduce

```bash
cargo build --release -p hizir-cli -p hizir-testkit --bins
./target/release/hizir-testserver 127.0.0.1:8737 &
/usr/bin/time -l ./target/release/hizir get "http://127.0.0.1:8737/files/1073741824/a.bin?rate=20000000" -c 8 -o /tmp
```

## Media (YouTube, real network)

`youtube_smallest_quality_end_to_end` (ignored test): yt-dlp resolves the page, the engine
downloads the video and audio tracks from googlevideo with 4 connections each, ffmpeg combines
them with `-c copy`.

| Choice | Size | Time (resolve excluded) |
|---|---|---|
| 144p MP4 (H.264 + AAC) | 14.9 MB | 1.8 s, including the combine step |

Resolving with `yt-dlp -J` takes ~3 s on its own and is cached for 10 minutes, so picking a
quality after opening the list does not run it again.
