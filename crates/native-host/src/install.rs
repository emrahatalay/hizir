//! Registers the native host with the user's browsers.
//!
//! Two manifest flavours exist: Chromium browsers allow callers by origin
//! (`allowed_origins`), Gecko browsers (Firefox, Zen, and forks) by add-on ID
//! (`allowed_extensions`). Each family reads its manifests from its own folders.
//!
//! macOS/Linux: `<name>.json` in each browser's `NativeMessagingHosts` folder.
//! Windows: manifest files in the app data folder plus a per-browser `HKCU` registry key.

use std::{
    io,
    path::{Path, PathBuf},
};

use serde::Serialize;

use crate::HOST_NAME;

/// ID of the unpacked Chromium extension in `extension/` (fixed by the `key` in its manifest).
/// Store builds get their own IDs; add them here when published.
pub const CHROMIUM_EXTENSION_IDS: &[&str] = &["njkdkdnhfapbopeapdcakklgdbpcdnfn"];

/// `browser_specific_settings.gecko.id` of the extension.
pub const GECKO_EXTENSION_IDS: &[&str] = &["hizir@hizir.app"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Chromium,
    Gecko,
}

#[derive(Debug, Serialize)]
struct HostManifest<'a> {
    name: &'a str,
    description: &'a str,
    path: &'a Path,
    #[serde(rename = "type")]
    kind: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    allowed_origins: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    allowed_extensions: Option<Vec<String>>,
}

pub fn manifest_json(host_binary: &Path, family: Family) -> io::Result<Vec<u8>> {
    let (allowed_origins, allowed_extensions) = match family {
        Family::Chromium => (
            Some(
                CHROMIUM_EXTENSION_IDS
                    .iter()
                    .map(|id| format!("chrome-extension://{id}/"))
                    .collect(),
            ),
            None,
        ),
        Family::Gecko => (
            None,
            Some(
                GECKO_EXTENSION_IDS
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
            ),
        ),
    };
    serde_json::to_vec_pretty(&HostManifest {
        name: HOST_NAME,
        description: "Hızır download manager",
        path: host_binary,
        kind: "stdio",
        allowed_origins,
        allowed_extensions,
    })
    .map_err(io::Error::other)
}

/// Installs for every detected browser; returns where the manifests went.
pub fn install(host_binary: &Path) -> io::Result<Vec<PathBuf>> {
    let mut installed = Vec::new();
    for family in [Family::Chromium, Family::Gecko] {
        installed.extend(platform::install(
            family,
            &manifest_json(host_binary, family)?,
        )?);
    }
    Ok(installed)
}

pub fn uninstall() -> io::Result<()> {
    platform::uninstall()
}

#[cfg(unix)]
fn file_name() -> String {
    format!("{HOST_NAME}.json")
}

#[cfg(unix)]
mod platform {
    use std::{fs, io, path::PathBuf};

    use super::{Family, file_name};

    /// Chromium profile roots under the per-user config folder.
    #[cfg(target_os = "macos")]
    const CHROMIUM: &[&str] = &[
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
    const CHROMIUM: &[&str] = &[
        "google-chrome",
        "google-chrome-beta",
        "chromium",
        "microsoft-edge",
        "BraveSoftware/Brave-Browser",
        "vivaldi",
    ];

    /// `(root, manifest folder)` pairs. Every Gecko fork reads Mozilla's folder; some forks
    /// read their own as well, which is covered when that fork is installed.
    fn locations(family: Family) -> Vec<(PathBuf, PathBuf)> {
        match family {
            Family::Chromium => chromium_base()
                .map(|base| {
                    CHROMIUM
                        .iter()
                        .map(|browser| {
                            let root = base.join(browser);
                            let dir = root.join("NativeMessagingHosts");
                            (root, dir)
                        })
                        .collect()
                })
                .unwrap_or_default(),
            Family::Gecko => gecko_locations(),
        }
    }

    #[cfg(target_os = "macos")]
    fn chromium_base() -> Option<PathBuf> {
        dirs::data_dir() // ~/Library/Application Support
    }

    #[cfg(not(target_os = "macos"))]
    fn chromium_base() -> Option<PathBuf> {
        dirs::config_dir() // ~/.config
    }

    #[cfg(target_os = "macos")]
    fn gecko_locations() -> Vec<(PathBuf, PathBuf)> {
        let Some(support) = dirs::data_dir() else {
            return Vec::new();
        };
        let mozilla = support.join("Mozilla");
        // Mozilla's folder is the documented one; create it when any Gecko browser is present.
        let gecko_installed = ["Firefox", "zen", "librewolf", "Waterfox", "Floorp"]
            .iter()
            .any(|name| support.join(name).is_dir());
        let root = if gecko_installed {
            support.clone()
        } else {
            mozilla.clone()
        };
        vec![(root, mozilla.join("NativeMessagingHosts"))]
    }

    #[cfg(not(target_os = "macos"))]
    fn gecko_locations() -> Vec<(PathBuf, PathBuf)> {
        let Some(home) = dirs::home_dir() else {
            return Vec::new();
        };
        // `~/.mozilla` is what Firefox and most forks read; forks with their own home folder
        // that read `<home>/native-messaging-hosts` are added when they exist.
        [".mozilla", ".zen", ".librewolf", ".waterfox", ".floorp"]
            .iter()
            .map(|name| {
                let root = home.join(name);
                let dir = root.join("native-messaging-hosts");
                (root, dir)
            })
            .collect()
    }

    pub fn install(family: Family, manifest: &[u8]) -> io::Result<Vec<PathBuf>> {
        let mut installed = Vec::new();
        for (root, dir) in locations(family) {
            if !root.is_dir() {
                continue;
            }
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
        for family in [Family::Chromium, Family::Gecko] {
            for (_, dir) in locations(family) {
                let path = dir.join(file_name());
                if path.exists() {
                    fs::remove_file(path)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use std::{fs, io, path::PathBuf, process::Command};

    use super::Family;
    use crate::{HOST_NAME, discovery::app_data_dir};

    const CHROMIUM: &[&str] = &[
        r"Software\Google\Chrome",
        r"Software\Chromium",
        r"Software\Microsoft\Edge",
        r"Software\BraveSoftware\Brave-Browser",
        r"Software\Vivaldi",
    ];
    /// Firefox and its forks (Zen included) look under Mozilla's key.
    const GECKO: &[&str] = &[r"Software\Mozilla"];

    fn browsers(family: Family) -> &'static [&'static str] {
        match family {
            Family::Chromium => CHROMIUM,
            Family::Gecko => GECKO,
        }
    }

    fn manifest_name(family: Family) -> String {
        match family {
            Family::Chromium => format!("{HOST_NAME}.json"),
            Family::Gecko => format!("{HOST_NAME}.gecko.json"),
        }
    }

    fn key(browser: &str) -> String {
        format!(r"HKCU\{browser}\NativeMessagingHosts\{HOST_NAME}")
    }

    pub fn install(family: Family, manifest: &[u8]) -> io::Result<Vec<PathBuf>> {
        let dir = app_data_dir().ok_or_else(|| io::Error::other("no data directory"))?;
        fs::create_dir_all(&dir)?;
        let path = dir.join(manifest_name(family));
        fs::write(&path, manifest)?;
        for browser in browsers(family) {
            // `reg` ships with Windows; it avoids a registry crate for a handful of writes.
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

    #[allow(
        clippy::unnecessary_wraps,
        reason = "same signature as the unix version"
    )]
    pub fn uninstall() -> io::Result<()> {
        for family in [Family::Chromium, Family::Gecko] {
            for browser in browsers(family) {
                let _ = Command::new("reg")
                    .args(["delete", &key(browser), "/f"])
                    .status();
            }
            if let Some(dir) = app_data_dir() {
                let _ = fs::remove_file(dir.join(manifest_name(family)));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(family: Family) -> serde_json::Value {
        let json = manifest_json(Path::new("/opt/hizir/hizir-native-host"), family).unwrap();
        serde_json::from_slice(&json).unwrap()
    }

    #[test]
    fn chromium_manifest_lists_extension_origins() {
        let value = parse(Family::Chromium);
        assert_eq!(value["name"], HOST_NAME);
        assert_eq!(value["type"], "stdio");
        assert_eq!(
            value["allowed_origins"][0],
            "chrome-extension://njkdkdnhfapbopeapdcakklgdbpcdnfn/"
        );
        assert!(value.get("allowed_extensions").is_none());
    }

    #[test]
    fn gecko_manifest_lists_addon_ids() {
        let value = parse(Family::Gecko);
        assert_eq!(value["allowed_extensions"][0], "hizir@hizir.app");
        assert!(value.get("allowed_origins").is_none());
    }
}
