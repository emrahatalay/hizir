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

## Reproduce

```bash
cargo build --release -p hizir-cli -p hizir-testkit --bins
./target/release/hizir-testserver 127.0.0.1:8737 &
/usr/bin/time -l ./target/release/hizir get "http://127.0.0.1:8737/files/1073741824/a.bin?rate=20000000" -c 8 -o /tmp
```
