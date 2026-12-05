//! Registers the native host with Chromium-based browsers for the current user.
//!
//! macOS/Linux: a manifest file in each installed browser's `NativeMessagingHosts` folder.
//! Windows: one manifest file in the app data folder plus a per-browser `HKCU` registry key.

use std::{
    io,
    path::{Path, PathBuf},
};

use serde::Serialize;

use crate::HOST_NAME;

/// ID of the unpacked extension in `extension/` (fixed by the `key` in its manifest).
/// Store builds get their own IDs; add them here when published.
pub const EXTENSION_IDS: &[&str] = &["njkdkdnhfapbopeapdcakklgdbpcdnfn"];

#[derive(Debug, Serialize)]
struct HostManifest<'a> {
    name: &'a str,
    description: &'a str,
    path: &'a Path,
    #[serde(rename = "type")]
    kind: &'a str,
    allowed_origins: Vec<String>,
}

pub fn manifest_json(host_binary: &Path) -> io::Result<Vec<u8>> {
    serde_json::to_vec_pretty(&HostManifest {
        name: HOST_NAME,
        description: "Hızır download manager",
        path: host_binary,
        kind: "stdio",
        allowed_origins: EXTENSION_IDS
            .iter()
            .map(|id| format!("chrome-extension://{id}/"))
            .collect(),
    })
    .map_err(io::Error::other)
}

/// Installs for every detected browser; returns where the manifest went.
pub fn install(host_binary: &Path) -> io::Result<Vec<PathBuf>> {
    let manifest = manifest_json(host_binary)?;
    platform::install(&manifest)
}

pub fn uninstall() -> io::Result<()> {
    platform::uninstall()
}

fn file_name() -> String {
    format!("{HOST_NAME}.json")
}

#[cfg(unix)]
mod platform {
    use std::{fs, io, path::PathBuf};

    use super::file_name;

    /// Browser profile roots relative to the per-user config folder.
    #[cfg(target_os = "macos")]
    const BROWSERS: &[&str] = &[
        "Google/Chrome",
        "Google/Chrome Beta",
        "Google/Chrome Canary",
        "Chromium",
        "Microsoft Edge",
        "BraveSoftware/Brave-Browser",
        "Vivaldi",
        "Arc/User Data",
    ];
    #[cfg(not(target_os = "macos"))]
    const BROWSERS: &[&str] = &[
        "google-chrome",
        "google-chrome-beta",
        "chromium",
        "microsoft-edge",
        "BraveSoftware/Brave-Browser",
        "vivaldi",
    ];

    fn roots() -> Vec<PathBuf> {
        #[cfg(target_os = "macos")]
        let base = dirs::data_dir(); // ~/Library/Application Support
        #[cfg(not(target_os = "macos"))]
        let base = dirs::config_dir(); // ~/.config
        base.map(|base| BROWSERS.iter().map(|browser| base.join(browser)).collect())
            .unwrap_or_default()
    }

    pub fn install(manifest: &[u8]) -> io::Result<Vec<PathBuf>> {
        let mut installed = Vec::new();
        for root in roots().into_iter().filter(|root| root.is_dir()) {
            let dir = root.join("NativeMessagingHosts");
            fs::create_dir_all(&dir)?;
            let path = dir.join(file_name());
            if fs::read(&path).ok().as_deref() != Some(manifest) {
                fs::write(&path, manifest)?;
            }
            installed.push(path);
        }
        Ok(installed)
    }

    pub fn uninstall() -> io::Result<()> {
        for root in roots() {
            let path = root.join("NativeMessagingHosts").join(file_name());
            if path.exists() {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use std::{fs, io, path::PathBuf, process::Command};

    use super::file_name;
    use crate::{HOST_NAME, discovery::app_data_dir};

    const BROWSERS: &[&str] = &[
        r"Software\Google\Chrome",
        r"Software\Chromium",
        r"Software\Microsoft\Edge",
        r"Software\BraveSoftware\Brave-Browser",
        r"Software\Vivaldi",
    ];

    fn key(browser: &str) -> String {
        format!(r"HKCU\{browser}\NativeMessagingHosts\{HOST_NAME}")
    }

    pub fn install(manifest: &[u8]) -> io::Result<Vec<PathBuf>> {
        let dir = app_data_dir().ok_or_else(|| io::Error::other("no data directory"))?;
        fs::create_dir_all(&dir)?;
        let path = dir.join(file_name());
        fs::write(&path, manifest)?;
        for browser in BROWSERS {
            // `reg` ships with Windows; it avoids a registry crate for four writes.
            let status = Command::new("reg")
                .args(["add", &key(browser), "/ve", "/t", "REG_SZ", "/d"])
                .arg(&path)
                .arg("/f")
                .status()?;
            if !status.success() {
                return Err(io::Error::other(format!("reg add failed for {browser}")));
            }
        }
        Ok(vec![path])
    }

    pub fn uninstall() -> io::Result<()> {
        for browser in BROWSERS {
            let _ = Command::new("reg")
                .args(["delete", &key(browser), "/f"])
                .status();
        }
        if let Some(dir) = app_data_dir() {
            let _ = fs::remove_file(dir.join(file_name()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_lists_extension_origins() {
        let json = manifest_json(Path::new("/opt/hizir/hizir-native-host")).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(value["name"], HOST_NAME);
        assert_eq!(value["type"], "stdio");
        assert_eq!(
            value["allowed_origins"][0],
            "chrome-extension://njkdkdnhfapbopeapdcakklgdbpcdnfn/"
        );
    }
}
