//! `ipc.json`: where the running app listens and the token it expects.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::APP_IDENTIFIER;

pub const FILE_NAME: &str = "ipc.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoint {
    pub port: u16,
    pub token: String,
}

/// The app data directory as Tauri computes it (`<data dir>/<identifier>`).
pub fn app_data_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|dir| dir.join(APP_IDENTIFIER))
}

pub fn read(dir: &Path) -> io::Result<Endpoint> {
    let text = fs::read_to_string(dir.join(FILE_NAME))?;
    serde_json::from_str(&text).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Writes atomically (temp file + rename) and, on Unix, readable by the owner only.
pub fn write(dir: &Path, endpoint: &Endpoint) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let temporary = dir.join(format!("{FILE_NAME}.tmp"));
    let text = serde_json::to_vec(endpoint).map_err(io::Error::other)?;
    write_private(&temporary, &text)?;
    fs::rename(temporary, dir.join(FILE_NAME))
}

/// Removes the file if it still describes `endpoint` (another instance may have replaced it).
pub fn remove(dir: &Path, endpoint: &Endpoint) {
    if read(dir).is_ok_and(|current| current == *endpoint) {
        let _ = fs::remove_file(dir.join(FILE_NAME));
    }
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let _ = fs::remove_file(path);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)
}

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // The per-user AppData folder is already private to the account on Windows.
    fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_read_remove() {
        let dir = tempfile::tempdir().unwrap();
        let endpoint = Endpoint {
            port: 4321,
            token: "abc".into(),
        };
        write(dir.path(), &endpoint).unwrap();
        assert_eq!(read(dir.path()).unwrap(), endpoint);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.path().join(FILE_NAME))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        remove(
            dir.path(),
            &Endpoint {
                port: 1,
                token: "other".into(),
            },
        );
        assert!(
            read(dir.path()).is_ok(),
            "a foreign endpoint must not delete the file"
        );
        remove(dir.path(), &endpoint);
        assert!(read(dir.path()).is_err());
    }
}
