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

/// Short "done" sound; best effort, silent where no player is available.
pub fn play_done_sound() {
    #[cfg(target_os = "macos")]
    let result = Command::new("afplay")
        .arg("/System/Library/Sounds/Glass.aiff")
        .spawn();
    #[cfg(target_os = "windows")]
    let result = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "[System.Media.SystemSounds]::Asterisk.Play()",
        ])
        .spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = Command::new("canberra-gtk-play")
        .args(["-i", "complete"])
        .spawn();
    if let Err(error) = result {
        tracing::debug!(%error, "done sound unavailable");
    }
}
