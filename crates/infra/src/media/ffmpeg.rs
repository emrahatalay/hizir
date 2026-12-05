//! `ffmpeg -c copy`: combines a video and an audio track, or moves a stream into another
//! container, without re-encoding.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Stdio,
};

use async_trait::async_trait;
use hizir_core::{domain::MediaError, ports::Muxer};
use tokio::process::Command;

use super::ToolFinder;

const TOOL: &str = "ffmpeg";

#[derive(Debug, Clone)]
pub struct FfmpegMuxer {
    tools: ToolFinder,
}

impl FfmpegMuxer {
    pub fn new(tools: ToolFinder) -> Self {
        Self { tools }
    }
}

#[async_trait]
impl Muxer for FfmpegMuxer {
    fn available(&self) -> bool {
        self.tools.find(TOOL).is_some()
    }

    async fn mux(
        &self,
        inputs: &[PathBuf],
        directory: &Path,
        name: &str,
    ) -> Result<(String, u64), MediaError> {
        let program = self.tools.find(TOOL).ok_or(MediaError::ToolMissing(TOOL))?;
        let final_name = free_name(directory, name);
        let (stem, extension) = split_name(&final_name);
        // Same extension, so ffmpeg picks the right container; hidden until complete.
        let temporary = directory.join(format!(".{stem}.hizir-mux.{extension}"));
        let mut command = Command::new(program);
        command
            .args(arguments(inputs, &temporary))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let output = command.output().await.map_err(|error| MediaError::Tool {
            tool: TOOL,
            message: error.to_string(),
        })?;
        if !output.status.success() {
            let _ = std::fs::remove_file(&temporary);
            return Err(MediaError::Tool {
                tool: TOOL,
                message: last_lines(&String::from_utf8_lossy(&output.stderr)),
            });
        }
        let target = directory.join(&final_name);
        std::fs::rename(&temporary, &target).map_err(|error| MediaError::Tool {
            tool: TOOL,
            message: error.to_string(),
        })?;
        let size = std::fs::metadata(&target).map_or(0, |meta| meta.len());
        Ok((final_name, size))
    }

    async fn remove(&self, paths: &[PathBuf]) {
        for path in paths {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Video first, audio second; streams are copied, never re-encoded.
fn arguments(inputs: &[PathBuf], output: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-hide_banner", "-loglevel", "error", "-y"]
        .iter()
        .map(OsString::from)
        .collect();
    for input in inputs {
        args.push("-i".into());
        args.push(input.into());
    }
    let maps: &[&str] = if inputs.len() > 1 {
        &["-map", "0:v:0", "-map", "1:a:0"]
    } else {
        // Optional maps skip data tracks (ID3 in MPEG-TS) that MP4 cannot hold.
        &["-map", "0:v?", "-map", "0:a?"]
    };
    args.extend(maps.iter().map(OsString::from));
    args.extend(["-c", "copy"].iter().map(OsString::from));
    if output
        .extension()
        .is_some_and(|extension| extension == "mp4" || extension == "m4a")
    {
        args.extend(["-movflags", "+faststart"].iter().map(OsString::from));
    }
    args.push(output.into());
    args
}

/// `name.ext`, or `name (2).ext`, `name (3).ext`… when taken.
fn free_name(directory: &Path, name: &str) -> String {
    if !directory.join(name).exists() {
        return name.to_string();
    }
    let (stem, extension) = split_name(name);
    (2..10_000)
        .map(|number| format!("{stem} ({number}).{extension}"))
        .find(|candidate| !directory.join(candidate).exists())
        .unwrap_or_else(|| name.to_string())
}

fn split_name(name: &str) -> (&str, &str) {
    name.rsplit_once('.').unwrap_or((name, "mp4"))
}

fn last_lines(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let tail = lines[lines.len().saturating_sub(3)..].join(" | ");
    tail.chars().take(500).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn combine_two_tracks_into_mp4() {
        let args = arguments(
            &[PathBuf::from("v.mp4"), PathBuf::from("a.m4a")],
            Path::new("/d/.out.hizir-mux.mp4"),
        );
        assert_eq!(
            text(&args).join(" "),
            "-hide_banner -loglevel error -y -i v.mp4 -i a.m4a -map 0:v:0 -map 1:a:0 \
             -c copy -movflags +faststart /d/.out.hizir-mux.mp4"
        );
    }

    #[test]
    fn remux_single_stream_into_mkv() {
        let args = arguments(&[PathBuf::from("s.ts")], Path::new("o.mkv"));
        assert_eq!(
            text(&args).join(" "),
            "-hide_banner -loglevel error -y -i s.ts -map 0:v? -map 0:a? -c copy o.mkv"
        );
    }

    #[test]
    fn free_name_skips_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(free_name(dir.path(), "a.mp4"), "a.mp4");
        std::fs::write(dir.path().join("a.mp4"), "").unwrap();
        std::fs::write(dir.path().join("a (2).mp4"), "").unwrap();
        assert_eq!(free_name(dir.path(), "a.mp4"), "a (3).mp4");
    }

    /// Runs against the real ffmpeg when it is installed (skipped otherwise, e.g. on CI).
    #[tokio::test]
    async fn combines_real_tracks_when_ffmpeg_is_installed() {
        let tools = ToolFinder::system();
        let Some(ffmpeg) = tools.find("ffmpeg") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let make = |args: &[&str]| {
            let status = std::process::Command::new(&ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-y"])
                .args(args)
                .current_dir(dir.path())
                .status()
                .unwrap();
            assert!(status.success());
        };
        make(&[
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=160x90:rate=10",
            "-t",
            "1",
            "-an",
            "v.mp4",
        ]);
        make(&[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440",
            "-t",
            "1",
            "-vn",
            "-c:a",
            "aac",
            "a.m4a",
        ]);
        std::fs::write(dir.path().join("Clip.mp4"), "taken").unwrap();

        let muxer = FfmpegMuxer::new(tools);
        let inputs = [dir.path().join("v.mp4"), dir.path().join("a.m4a")];
        let (name, size) = muxer.mux(&inputs, dir.path(), "Clip.mp4").await.unwrap();
        assert_eq!(name, "Clip (2).mp4");
        assert!(size > 0);
        assert_eq!(
            std::fs::metadata(dir.path().join(&name)).unwrap().len(),
            size
        );
        assert!(
            !dir.path().join(".Clip (2).hizir-mux.mp4").exists(),
            "temporary file renamed"
        );
        muxer.remove(&inputs).await;
        assert!(!inputs[0].exists() && !inputs[1].exists());

        let broken = muxer
            .mux(&[dir.path().join("missing.mp4")], dir.path(), "x.mp4")
            .await;
        assert!(matches!(
            broken,
            Err(MediaError::Tool { tool: "ffmpeg", .. })
        ));
    }

    #[tokio::test]
    async fn missing_tool_is_reported() {
        let muxer = FfmpegMuxer::new(ToolFinder::in_dirs(Vec::new()));
        assert!(!muxer.available());
        let result = muxer
            .mux(&[PathBuf::from("x")], Path::new("."), "o.mp4")
            .await;
        assert_eq!(result, Err(MediaError::ToolMissing("ffmpeg")));
    }
}
