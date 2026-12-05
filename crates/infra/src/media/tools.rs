//! Finds external programs (`ffmpeg`, `yt-dlp`). GUI apps on macOS do not inherit the shell's
//! `PATH`, so the usual package manager folders are searched as well. Lookups happen on every
//! call, so a tool installed while the app runs is picked up without a restart.

use std::{
    env,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone)]
pub struct ToolFinder {
    dirs: Option<Vec<PathBuf>>,
}

impl ToolFinder {
    /// `PATH` plus Homebrew, `/usr/local/bin`, `/usr/bin` and `~/.local/bin`.
    pub fn system() -> Self {
        Self { dirs: None }
    }

    /// Only the given folders (tests).
    pub fn in_dirs(dirs: Vec<PathBuf>) -> Self {
        Self { dirs: Some(dirs) }
    }

    pub fn find(&self, name: &str) -> Option<PathBuf> {
        let file = if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_string()
        };
        self.search_dirs()
            .into_iter()
            .map(|dir| dir.join(&file))
            .find(|path| is_executable(path))
    }

    fn search_dirs(&self) -> Vec<PathBuf> {
        if let Some(dirs) = &self.dirs {
            return dirs.clone();
        }
        let mut dirs: Vec<PathBuf> = env::var_os("PATH")
            .map(|path| env::split_paths(&path).collect())
            .unwrap_or_default();
        dirs.extend(
            ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"]
                .into_iter()
                .map(PathBuf::from),
        );
        if let Some(home) = env::var_os("HOME") {
            dirs.push(Path::new(&home).join(".local/bin"));
        }
        dirs
    }
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn finds_only_executables_in_the_given_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let tool = dir.path().join("ffmpeg");
        std::fs::write(&tool, "#!/bin/sh\n").unwrap();
        let finder = ToolFinder::in_dirs(vec![dir.path().to_path_buf()]);
        assert_eq!(finder.find("ffmpeg"), None, "not executable yet");
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(finder.find("ffmpeg"), Some(tool));
        assert_eq!(finder.find("yt-dlp"), None);
    }
}
