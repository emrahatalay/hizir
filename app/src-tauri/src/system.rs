//! Operating system actions requested by the user ("shut down when done").

use std::process::Command;

pub fn power_off() {
    #[cfg(target_os = "macos")]
    let result = Command::new("osascript")
        .args(["-e", "tell application \"System Events\" to shut down"])
        .spawn();
    #[cfg(target_os = "windows")]
    let result = Command::new("shutdown").args(["/s", "/t", "60"]).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = Command::new("systemctl").arg("poweroff").spawn();
    if let Err(error) = result {
        tracing::error!(%error, "power off failed");
    }
}
