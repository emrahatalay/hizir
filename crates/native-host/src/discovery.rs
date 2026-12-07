//! `ipc.json` and single-instance locking: where the running app listens, the token it
//! expects, and file locks preventing duplicate desktop or launch processes.

use std::{
    fs::{self, File, TryLockError},
    io::{self, BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::{
    APP_IDENTIFIER,
    protocol::{Envelope, Request, Response},
};

pub const FILE_NAME: &str = "ipc.json";
pub const INSTANCE_LOCK_FILE: &str = "instance.lock";
pub const LAUNCH_LOCK_FILE: &str = "launch.lock";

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

/// Acquires an exclusive process-lifetime lock on `<dir>/instance.lock`.
/// Returns `Ok(None)` when another Hızır desktop process already holds the lock.
pub fn try_lock_instance(dir: &Path) -> io::Result<Option<File>> {
    fs::create_dir_all(dir)?;
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(INSTANCE_LOCK_FILE))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// Serializes concurrent `hizir-native-host` attempts to spawn the desktop app so only the
/// first caller starts `hizir-desktop --hidden` while the others wait and connect to it.
pub fn lock_launch(dir: &Path) -> io::Result<File> {
    fs::create_dir_all(dir)?;
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(LAUNCH_LOCK_FILE))?;
    file.lock()?;
    Ok(file)
}

/// Sends one authenticated request to the running desktop instance listed in `<dir>/ipc.json`.
pub fn send_request(
    dir: &Path,
    request: &Request,
    connect_timeout: Duration,
    io_timeout: Duration,
) -> io::Result<Response> {
    let Endpoint { port, token } = read(dir)?;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, connect_timeout)?;
    stream.set_read_timeout(Some(io_timeout))?;
    stream.set_write_timeout(Some(io_timeout))?;
    let mut line = serde_json::to_vec(&Envelope {
        token,
        request: request.clone(),
    })
    .map_err(io::Error::other)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply)?;
    serde_json::from_str(&reply).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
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

    #[test]
    fn instance_lock_prevents_second_holder() {
        let dir = tempfile::tempdir().unwrap();
        let first = try_lock_instance(dir.path()).unwrap();
        assert!(first.is_some());
        let second = try_lock_instance(dir.path()).unwrap();
        assert!(second.is_none());
        drop(first);
        let third = try_lock_instance(dir.path()).unwrap();
        assert!(third.is_some());
    }
}
