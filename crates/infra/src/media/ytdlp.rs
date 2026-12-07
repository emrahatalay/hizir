//! Video pages (`YouTube`, Instagram, ...) through `yt-dlp`: it only lists the formats and their
//! direct URLs; Hızır's own engine downloads them over parallel connections and `ffmpeg`
//! combines the video and audio tracks.

use std::{
    collections::HashMap,
    io::Write,
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use async_trait::async_trait;
use hizir_core::{
    domain::{
        ChoiceKind, Header, MediaChoice, MediaError, MediaKind, MediaOption, MediaPlan, MediaQuery,
        MediaStream, ResolvedMedia,
    },
    ports::MediaResolver,
};
use serde::Deserialize;
use tokio::process::Command;
use url::Url;

use super::{ToolFinder, codec_names, combined_extension, estimate_size, quality_label};

const TOOL: &str = "yt-dlp";
const TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Debug, Clone)]
pub struct YtDlpResolver {
    tools: ToolFinder,
    proxy: Arc<Mutex<Option<String>>>,
}

impl YtDlpResolver {
    pub fn new(tools: ToolFinder) -> Self {
        Self {
            tools,
            proxy: Arc::default(),
        }
    }

    pub fn set_proxy(&self, proxy: Option<String>) {
        *self.proxy.lock().unwrap_or_else(PoisonError::into_inner) = proxy
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
    }

    fn current_proxy(&self) -> Option<String> {
        self.proxy
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl MediaResolver for YtDlpResolver {
    fn supports(&self, kind: MediaKind) -> bool {
        kind == MediaKind::Page
    }

    async fn resolve(&self, query: &MediaQuery) -> Result<ResolvedMedia, MediaError> {
        let program = self.tools.find(TOOL).ok_or(MediaError::ToolMissing(TOOL))?;
        let proxy = self.current_proxy();
        // The browser's sign-in (Instagram, age-restricted videos) goes in a private temporary
        // file, never on the command line where other processes could read it. Removed on drop.
        let jar = header(&query.headers, "cookie")
            .and_then(|cookies| cookie_jar(&query.url, cookies))
            .map(|text| write_jar(&text))
            .transpose()?;
        let Some(jar) = jar else {
            return run(&program, query, None, proxy.as_deref()).await;
        };
        let signed_in = run(&program, query, Some(jar.path()), proxy.as_deref()).await;
        drop(jar);
        match signed_in {
            // Signed-in YouTube clients sometimes get only storyboards; the same page often
            // resolves fine anonymously. The first error is kept if that fails too.
            Err(error @ (MediaError::Tool { .. } | MediaError::Unsupported(_))) => {
                run(&program, query, None, proxy.as_deref())
                    .await
                    .map_err(|_| error)
            }
            other => other,
        }
    }
}

/// One `yt-dlp -J` call, with or without the browser's cookies.
async fn run(
    program: &std::path::Path,
    query: &MediaQuery,
    cookies: Option<&std::path::Path>,
    proxy: Option<&str>,
) -> Result<ResolvedMedia, MediaError> {
    let mut command = Command::new(program);
    // Hızır picks formats itself, so yt-dlp's own selection must not fail the dump, and a
    // user config (e.g. `-f ...`) must not change it.
    command.args([
        "-J",
        "--no-playlist",
        "--no-warnings",
        "--ignore-config",
        "--ignore-no-formats-error",
    ]);
    if let Some(proxy) = proxy {
        command.arg("--proxy").arg(proxy);
    }
    if let Some(agent) = header(&query.headers, "user-agent") {
        command.arg("--user-agent").arg(agent);
    }
    if let Some(cookies) = cookies {
        command.arg("--cookies").arg(cookies);
    }
    command
        .arg("--")
        .arg(query.url.as_str())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let output = tokio::time::timeout(TIMEOUT, command.output())
        .await
        .map_err(|_| tool_error("timed out"))?
        .map_err(|error| tool_error(&error.to_string()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr
            .lines()
            .rev()
            .find(|line| line.contains("ERROR"))
            .or_else(|| stderr.lines().last())
            .unwrap_or("failed");
        return Err(tool_error(message.trim()));
    }
    let info: Info = serde_json::from_slice(&output.stdout)
        .map_err(|error| tool_error(&format!("unexpected output: {error}")))?;
    options(info, query)
}

fn tool_error(message: &str) -> MediaError {
    MediaError::Tool {
        tool: TOOL,
        message: message.chars().take(500).collect(),
    }
}

/// The browser's `Cookie` header as a Netscape cookie file for the page's site.
fn cookie_jar(url: &Url, cookies: &str) -> Option<String> {
    let host = url.host_str()?;
    let domain = format!(".{}", host.strip_prefix("www.").unwrap_or(host));
    let secure = if url.scheme() == "https" {
        "TRUE"
    } else {
        "FALSE"
    };
    let lines: Vec<String> = cookies
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .filter(|(name, value)| {
            !name.is_empty() && !name.contains(char::is_whitespace) && !value.contains('\t')
        })
        .map(|(name, value)| format!("{domain}\tTRUE\t/\t{secure}\t2147483647\t{name}\t{value}"))
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(format!(
        "# Netscape HTTP Cookie File\n{}\n",
        lines.join("\n")
    ))
}

/// Created readable by the user only.
fn write_jar(text: &str) -> Result<tempfile::NamedTempFile, MediaError> {
    let mut file = tempfile::Builder::new()
        .prefix("hizir-cookies-")
        .suffix(".txt")
        .tempfile()
        .map_err(|error| tool_error(&error.to_string()))?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.flush())
        .map_err(|error| tool_error(&error.to_string()))?;
    Ok(file)
}

fn header<'a>(headers: &'a [Header], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case(name))
        .map(|header| header.value.as_str())
}

#[derive(Debug, Deserialize)]
struct Info {
    title: Option<String>,
    is_live: Option<bool>,
    live_status: Option<String>,
    duration: Option<f64>,
    #[serde(default)]
    formats: Vec<Format>,
}

#[derive(Debug, Clone, Deserialize)]
struct Format {
    #[serde(rename = "format_id")]
    id: String,
    url: Option<String>,
    protocol: Option<String>,
    ext: Option<String>,
    vcodec: Option<String>,
    acodec: Option<String>,
    height: Option<u32>,
    fps: Option<f64>,
    audio_channels: Option<u32>,
    filesize: Option<f64>,
    filesize_approx: Option<f64>,
    /// Average total bitrate in kbit/s.
    tbr: Option<f64>,
    #[serde(default)]
    has_drm: serde_json::Value,
    #[serde(default)]
    http_headers: HashMap<String, String>,
}

impl Format {
    fn has_video(&self) -> bool {
        self.vcodec.as_deref().is_some_and(|codec| codec != "none")
    }

    fn has_audio(&self) -> bool {
        self.acodec.as_deref().is_some_and(|codec| codec != "none")
    }

    fn ext(&self) -> &str {
        self.ext.as_deref().unwrap_or("")
    }

    fn bitrate(&self) -> u64 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let bits = (self.tbr.unwrap_or(0.0) * 1000.0) as u64;
        bits
    }

    fn size(&self, duration: f64) -> Option<u64> {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        self.filesize
            .or(self.filesize_approx)
            .map(|size| size as u64)
            .filter(|size| *size > 0)
            .or_else(|| estimate_size(self.bitrate(), duration))
    }

    fn stream(&self, extension: &str) -> Option<MediaStream> {
        let url = Url::parse(self.url.as_deref()?).ok()?;
        let mut headers: Vec<Header> = self
            .http_headers
            .iter()
            .map(|(name, value)| Header {
                name: name.clone(),
                value: value.clone(),
            })
            .collect();
        headers.sort_by(|a, b| a.name.cmp(&b.name));
        Some(MediaStream {
            url,
            headers,
            extension: extension.to_string(),
        })
    }
}

#[allow(clippy::too_many_lines)] // paired, progressive and audio-only lists in one place
fn options(info: Info, query: &MediaQuery) -> Result<ResolvedMedia, MediaError> {
    let live = info.is_live == Some(true)
        || matches!(info.live_status.as_deref(), Some("is_live" | "is_upcoming"));
    if live {
        return Err(MediaError::Live);
    }
    let duration = info.duration.unwrap_or(0.0);
    // Direct files only: the engine fetches them with ranges; DRM formats are never offered.
    let formats: Vec<&Format> = info
        .formats
        .iter()
        .filter(|format| matches!(format.protocol.as_deref(), Some("https" | "http")))
        .filter(|format| format.url.is_some())
        .filter(|format| format.has_drm != serde_json::Value::Bool(true))
        .collect();
    if formats.is_empty() {
        return Err(
            if info
                .formats
                .iter()
                .any(|f| f.has_drm == serde_json::Value::Bool(true))
            {
                MediaError::Encrypted
            } else {
                MediaError::Unsupported("no downloadable format".into())
            },
        );
    }

    // Stereo AAC (M4A) or Opus (WebM): plays everywhere. Surround, AC-3 and the
    // dynamic-range-compressed (`-drc`) variants are only used when nothing else exists.
    let best_audio = |ext: &str| {
        let codec = if ext == "m4a" { "mp4a" } else { "opus" };
        formats
            .iter()
            .copied()
            .filter(|format| format.has_audio() && !format.has_video() && format.ext() == ext)
            .max_by_key(|format| {
                (
                    format.acodec.as_deref().unwrap_or("").starts_with(codec),
                    format.audio_channels.is_none_or(|channels| channels <= 2),
                    !format.id.ends_with("-drc"),
                    format.bitrate(),
                )
            })
    };
    let m4a = best_audio("m4a");
    let webm_audio = best_audio("webm");

    // Best video-only format per height: MP4 before WebM, higher frame rate, H.264 for
    // compatibility, then bitrate.
    let mut videos: Vec<&Format> = formats
        .iter()
        .copied()
        .filter(|format| format.has_video() && !format.has_audio() && format.height.is_some())
        .collect();
    videos.sort_by(|a, b| {
        let key = |format: &Format| {
            (
                std::cmp::Reverse(format.height.unwrap_or(0)),
                format.ext() != "mp4",
                std::cmp::Reverse(fps_class(format.fps)),
                !format.vcodec.as_deref().unwrap_or("").starts_with("avc1"),
                std::cmp::Reverse(format.bitrate()),
            )
        };
        key(a).cmp(&key(b))
    });
    videos.dedup_by_key(|format| format.height);

    let mut options = Vec::new();
    for video in &videos {
        let audio = if video.ext() == "webm" {
            webm_audio.or(m4a)
        } else {
            m4a.or(webm_audio)
        };
        let Some(audio) = audio else {
            continue;
        };
        let video_ext = if video.ext() == "webm" { "webm" } else { "mp4" };
        let audio_ext = if audio.ext() == "webm" { "webm" } else { "m4a" };
        let (Some(video_stream), Some(audio_stream)) =
            (video.stream(video_ext), audio.stream(audio_ext))
        else {
            continue;
        };
        let output = combined_extension(video_ext, audio_ext);
        options.push(MediaOption {
            choice: MediaChoice {
                id: format!("{}+{}", video.id, audio.id),
                kind: ChoiceKind::Video,
                label: format!(
                    "{} {}",
                    quality_label(video.height, video.fps, video.bitrate()),
                    output.to_uppercase()
                ),
                detail: codec_names([
                    video.vcodec.as_deref().unwrap_or(""),
                    audio.acodec.as_deref().unwrap_or(""),
                ]),
                size: video
                    .size(duration)
                    .zip(audio.size(duration))
                    .map(|(video, audio)| video + audio),
                available: true,
                note: None,
            },
            plan: MediaPlan {
                streams: vec![video_stream, audio_stream],
                output_extension: output.to_string(),
                mux: true,
            },
        });
    }

    // Formats with both tracks need no combining; offered for heights not listed yet.
    let covered: Vec<Option<u32>> = videos.iter().map(|format| format.height).collect();
    let mut progressive: Vec<&Format> = formats
        .iter()
        .copied()
        .filter(|format| format.has_video() && format.has_audio())
        .filter(|format| !covered.contains(&format.height))
        .collect();
    progressive.sort_by_key(|format| std::cmp::Reverse((format.height, format.bitrate())));
    progressive.dedup_by_key(|format| format.height);
    for format in progressive {
        let extension = match format.ext() {
            "" => "mp4",
            ext => ext,
        };
        let Some(stream) = format.stream(extension) else {
            continue;
        };
        options.push(MediaOption {
            choice: MediaChoice {
                id: format.id.clone(),
                kind: ChoiceKind::Video,
                label: format!(
                    "{} {}",
                    quality_label(format.height, format.fps, format.bitrate()),
                    extension.to_uppercase()
                ),
                detail: codec_names([
                    format.vcodec.as_deref().unwrap_or(""),
                    format.acodec.as_deref().unwrap_or(""),
                ]),
                size: format.size(duration),
                available: true,
                note: None,
            },
            plan: MediaPlan {
                streams: vec![stream],
                output_extension: extension.to_string(),
                mux: false,
            },
        });
    }
    // Keep the list ordered by height after mixing in progressive formats.
    options.sort_by_key(|option| std::cmp::Reverse(label_height(&option.choice.label)));

    if let Some(audio) = m4a.or(webm_audio) {
        let extension = if audio.ext() == "webm" { "webm" } else { "m4a" };
        if let Some(stream) = audio.stream(extension) {
            options.push(MediaOption {
                choice: MediaChoice {
                    id: audio.id.clone(),
                    kind: ChoiceKind::Audio,
                    label: format!(
                        "{} kbps {}",
                        audio.bitrate() / 1000,
                        extension.to_uppercase()
                    ),
                    detail: codec_names([audio.acodec.as_deref().unwrap_or("")]),
                    size: audio.size(duration),
                    available: true,
                    note: None,
                },
                plan: MediaPlan {
                    streams: vec![stream],
                    output_extension: extension.to_string(),
                    mux: false,
                },
            });
        }
    }
    if options.is_empty() {
        return Err(MediaError::Unsupported("no downloadable format".into()));
    }
    Ok(ResolvedMedia {
        title: info
            .title
            .filter(|title| !title.trim().is_empty())
            .or_else(|| query.title.clone())
            .unwrap_or_else(|| "video".into()),
        options,
    })
}

/// 60 fps and 30 fps versions of a height are told apart only by preferring the higher one.
fn fps_class(fps: Option<f64>) -> u8 {
    u8::from(fps.unwrap_or(0.0) > 30.5)
}

fn label_height(label: &str) -> u32 {
    label
        .split('p')
        .next()
        .and_then(|height| height.parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query() -> MediaQuery {
        MediaQuery {
            kind: MediaKind::Page,
            url: Url::parse("https://www.youtube.com/watch?v=x").unwrap(),
            title: Some("Fallback".into()),
            headers: Vec::new(),
        }
    }

    const SAMPLE: &str = r#"{
      "title": "Sample video", "duration": 100, "is_live": false,
      "formats": [
        {"format_id": "sb0", "protocol": "mhtml", "url": "https://i.test/sb", "vcodec": "none", "acodec": "none"},
        {"format_id": "140-drc", "protocol": "https", "url": "https://v.test/140d", "ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.2", "tbr": 129.5, "audio_channels": 2},
        {"format_id": "258", "protocol": "https", "url": "https://v.test/258", "ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.2", "tbr": 387, "audio_channels": 6},
        {"format_id": "328", "protocol": "https", "url": "https://v.test/328", "ext": "m4a", "vcodec": "none", "acodec": "ec-3", "tbr": 384, "audio_channels": 6},
        {"format_id": "140", "protocol": "https", "url": "https://v.test/140", "ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.2", "tbr": 129.5, "filesize": 1600000},
        {"format_id": "251", "protocol": "https", "url": "https://v.test/251", "ext": "webm", "vcodec": "none", "acodec": "opus", "tbr": 140},
        {"format_id": "18", "protocol": "https", "url": "https://v.test/18", "ext": "mp4", "vcodec": "avc1.42001E", "acodec": "mp4a.40.2", "height": 360, "fps": 30, "tbr": 500},
        {"format_id": "137", "protocol": "https", "url": "https://v.test/137", "ext": "mp4", "vcodec": "avc1.640028", "acodec": "none", "height": 1080, "fps": 30, "tbr": 4000, "filesize": 50000000, "http_headers": {"User-Agent": "UA"}},
        {"format_id": "299", "protocol": "https", "url": "https://v.test/299", "ext": "mp4", "vcodec": "avc1.64002a", "acodec": "none", "height": 1080, "fps": 60, "tbr": 6000},
        {"format_id": "248", "protocol": "https", "url": "https://v.test/248", "ext": "webm", "vcodec": "vp9", "acodec": "none", "height": 1080, "fps": 30, "tbr": 3000},
        {"format_id": "313", "protocol": "https", "url": "https://v.test/313", "ext": "webm", "vcodec": "vp9", "acodec": "none", "height": 2160, "fps": 30, "tbr": 15000},
        {"format_id": "hls", "protocol": "m3u8_native", "url": "https://v.test/x.m3u8", "ext": "mp4", "vcodec": "avc1", "acodec": "mp4a", "height": 720}
      ]
    }"#;

    #[test]
    fn formats_become_paired_choices() {
        let info: Info = serde_json::from_str(SAMPLE).unwrap();
        let resolved = options(info, &query()).unwrap();
        assert_eq!(resolved.title, "Sample video");
        let summary: Vec<(&str, &str)> = resolved
            .options
            .iter()
            .map(|option| (option.choice.id.as_str(), option.choice.label.as_str()))
            .collect();
        assert_eq!(
            summary,
            [
                ("313+251", "2160p WEBM"),
                ("299+140", "1080p60 MP4"),
                ("18", "360p MP4"),
                ("140", "129 kbps M4A"),
            ]
        );
        let uhd = &resolved.options[0];
        assert!(uhd.plan.mux);
        assert_eq!(uhd.plan.streams[1].extension, "webm");
        assert_eq!(uhd.choice.detail.as_deref(), Some("VP9 + Opus"));
        let hd = &resolved.options[1];
        assert_eq!(hd.plan.output_extension, "mp4");
        assert_eq!(hd.plan.streams[0].url.as_str(), "https://v.test/299");
        // 6000 kbps × 100 s estimated, plus the audio's exact size.
        assert_eq!(hd.choice.size, Some(75_000_000 + 1_600_000));
        let progressive = &resolved.options[2];
        assert!(!progressive.plan.mux);
        assert_eq!(resolved.options[3].choice.kind, ChoiceKind::Audio);
    }

    #[test]
    fn live_and_drm_are_refused() {
        let live: Info =
            serde_json::from_str(r#"{"live_status": "is_live", "formats": []}"#).unwrap();
        assert_eq!(options(live, &query()).unwrap_err(), MediaError::Live);
        let drm: Info = serde_json::from_str(
            r#"{"formats": [{"format_id": "1", "protocol": "https", "url": "https://v.test/1", "has_drm": true}]}"#,
        )
        .unwrap();
        assert_eq!(options(drm, &query()).unwrap_err(), MediaError::Encrypted);
    }

    #[test]
    fn headers_are_passed_on() {
        let info: Info = serde_json::from_str(SAMPLE).unwrap();
        let format = info.formats.iter().find(|f| f.id == "137").unwrap();
        let stream = format.stream("mp4").unwrap();
        assert_eq!(
            stream.headers,
            [Header {
                name: "User-Agent".into(),
                value: "UA".into()
            }]
        );
    }

    #[test]
    fn browser_cookies_become_a_cookie_file() {
        let url = Url::parse("https://www.instagram.com/reel/abc/").unwrap();
        let jar = cookie_jar(&url, "sessionid=s%3A1; csrftoken=x=y; broken; =v").unwrap();
        assert_eq!(
            jar,
            "# Netscape HTTP Cookie File\n\
             .instagram.com\tTRUE\t/\tTRUE\t2147483647\tsessionid\ts%3A1\n\
             .instagram.com\tTRUE\t/\tTRUE\t2147483647\tcsrftoken\tx=y\n"
        );
        assert_eq!(cookie_jar(&url, "  ;  "), None);
    }

    #[test]
    fn cookie_file_is_private() {
        let file = write_jar("# Netscape HTTP Cookie File\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(file.path()).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0);
        }
        let path = file.path().to_path_buf();
        drop(file);
        assert!(!path.exists());
    }

    /// A stand-in `yt-dlp`: signed in it lists only storyboards, as `YouTube` sometimes does for
    /// logged-in clients; without cookies it lists real formats. Fails if format checks or user
    /// config are left on.
    #[cfg(unix)]
    fn fake_ytdlp(dir: &std::path::Path) -> ToolFinder {
        use std::os::unix::fs::PermissionsExt;
        let sample = dir.join("sample.json");
        std::fs::write(&sample, SAMPLE).unwrap();
        let script = format!(
            r#"#!/bin/sh
case " $* " in *" --ignore-no-formats-error "*) ;; *) echo "ERROR: Requested format is not available" >&2; exit 1;; esac
case " $* " in *" --ignore-config "*) ;; *) echo "ERROR: config read" >&2; exit 1;; esac
case " $* " in
  *" --cookies "*) echo '{{"title":"T","formats":[{{"format_id":"sb0","protocol":"mhtml","url":"https://i.test/sb","vcodec":"none","acodec":"none"}}]}}' ;;
  *) cat '{}' ;;
esac
"#,
            sample.display()
        );
        let tool = dir.join(TOOL);
        std::fs::write(&tool, script).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        ToolFinder::in_dirs(vec![dir.to_path_buf()])
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn signed_in_failure_retries_without_cookies() {
        let dir = tempfile::tempdir().unwrap();
        let ytdlp = YtDlpResolver::new(fake_ytdlp(dir.path()));
        let mut signed_in = query();
        signed_in.headers.push(Header {
            name: "Cookie".into(),
            value: "SID=x".into(),
        });
        let media = ytdlp.resolve(&signed_in).await.unwrap();
        assert_eq!(media.title, "Sample video");
        assert_eq!(media.options.len(), 4);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn without_cookies_there_is_no_retry() {
        let dir = tempfile::tempdir().unwrap();
        let ytdlp = YtDlpResolver::new(fake_ytdlp(dir.path()));
        let media = ytdlp.resolve(&query()).await.unwrap();
        assert_eq!(media.title, "Sample video");
    }

    /// `HIZIR_YTDLP_JSON=dump.json cargo test -p hizir-infra real_dump -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a yt-dlp -J dump"]
    fn real_dump() {
        let path = std::env::var("HIZIR_YTDLP_JSON").unwrap();
        let info: Info = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for option in options(info, &query()).unwrap().options {
            let streams: Vec<&str> = option
                .plan
                .streams
                .iter()
                .map(|s| s.extension.as_str())
                .collect();
            println!(
                "{:<10} {:<22} {:<16} {:?} {:?} -> {}",
                option.choice.id,
                option.choice.label,
                option.choice.detail.unwrap_or_default(),
                option.choice.size,
                streams,
                option.plan.output_extension
            );
        }
    }
}
