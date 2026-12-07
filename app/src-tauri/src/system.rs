//! Operating system actions requested by the user ("shut down when done").

use std::{
    process::{Command, Stdio},
    time::Duration,
};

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

/// Runs the user's virus checker on a finished file with a hard timeout, killing the child if
/// it hangs. Returns `Ok(false)` when the program reported a problem (non-zero exit).
pub async fn scan_file(
    program: &str,
    arguments: &[String],
    timeout: Duration,
) -> std::io::Result<bool> {
    let mut command = tokio::process::Command::new(program.trim());
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let status = tokio::time::timeout(timeout, command.status())
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "virus scan timed out"))??;
    Ok(status.success())
}
