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

/// Runs the user's virus checker on a finished file and waits for it. `Ok(false)` when the
/// program reported a problem (non-zero exit).
pub fn scan_file(program: &str, arguments: &[String]) -> std::io::Result<bool> {
    let mut command = Command::new(program.trim());
    command.args(arguments);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(command.status()?.success())
}
