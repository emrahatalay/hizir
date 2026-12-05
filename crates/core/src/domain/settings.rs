use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::Connections;

/// Daily time window in which the queue may run (local time, minutes since midnight).
/// `start > stop` means the window crosses midnight (e.g. 23:00–07:00).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct QueueWindow {
    pub start_minute: u16,
    pub stop_minute: u16,
}

pub const MINUTES_PER_DAY: u16 = 24 * 60;

impl QueueWindow {
    pub const fn contains(self, minute: u16) -> bool {
        if self.start_minute <= self.stop_minute {
            minute >= self.start_minute && minute < self.stop_minute
        } else {
            minute >= self.start_minute || minute < self.stop_minute
        }
    }

    /// Minutes until the window next opens (0 when inside it).
    pub const fn minutes_until_open(self, minute: u16) -> u16 {
        if self.contains(minute) {
            0
        } else {
            (self.start_minute + MINUTES_PER_DAY - minute) % MINUTES_PER_DAY
        }
    }
}

/// UI language. Adding a language means adding a translation file in the UI and a variant here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Language {
    #[default]
    En,
    Tr,
}

impl Language {
    /// Maps a BCP 47 tag such as `tr-TR` to a supported language, falling back to English.
    pub fn from_tag(tag: &str) -> Self {
        match tag
            .split(['-', '_'])
            .next()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("tr") => Self::Tr,
            _ => Self::En,
        }
    }
}

/// Color scheme of the UI; `System` follows the operating system's light/dark setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[allow(clippy::struct_excessive_bools)] // independent user preferences, saved as JSON
pub struct Settings {
    pub theme: Theme,
    /// `None` follows the operating system language.
    pub language: Option<Language>,
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub download_dir: PathBuf,
    pub connections: Connections,
    /// Upper bound in adaptive mode.
    pub max_connections: u8,
    /// Total connection limit across all downloads to the same host.
    pub max_per_host: u16,
    pub max_concurrent: u8,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub global_speed_limit: Option<u64>,
    /// Put files into subfolders by type.
    pub categorize: bool,
    pub queue_window: Option<QueueWindow>,
    pub shutdown_when_done: bool,
    pub max_retries: u8,
    pub capture_browser: bool,
    pub proxy: Option<String>,
    /// Show the file information dialog before a captured download starts.
    pub confirm_downloads: bool,
    /// Open a progress window for every download that starts.
    pub show_progress_window: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            language: None,
            download_dir: PathBuf::new(),
            connections: Connections::Adaptive,
            max_connections: 16,
            max_per_host: 16,
            max_concurrent: 3,
            global_speed_limit: None,
            categorize: true,
            queue_window: None,
            shutdown_when_done: false,
            max_retries: 5,
            capture_browser: true,
            proxy: None,
            confirm_downloads: true,
            show_progress_window: true,
        }
    }
}

impl Settings {
    /// Clamps user input into safe ranges.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        self.max_connections = self.max_connections.clamp(1, 32);
        self.max_concurrent = self.max_concurrent.clamp(1, 32);
        self.max_per_host = self.max_per_host.clamp(1, 256);
        if let Connections::Fixed(count) = self.connections {
            self.connections = Connections::Fixed(count.clamp(1, 32));
        }
        if let Some(window) = &mut self.queue_window {
            window.start_minute %= MINUTES_PER_DAY;
            window.stop_minute %= MINUTES_PER_DAY;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_within_a_day() {
        let window = QueueWindow {
            start_minute: 60,
            stop_minute: 120,
        };
        assert!(window.contains(60));
        assert!(!window.contains(120));
        assert_eq!(window.minutes_until_open(30), 30);
        assert_eq!(window.minutes_until_open(130), MINUTES_PER_DAY - 70);
    }

    #[test]
    fn window_across_midnight() {
        let window = QueueWindow {
            start_minute: 23 * 60,
            stop_minute: 7 * 60,
        };
        assert!(window.contains(23 * 60 + 30));
        assert!(window.contains(60));
        assert!(!window.contains(12 * 60));
        assert_eq!(window.minutes_until_open(22 * 60), 60);
    }

    #[test]
    fn language_from_tag() {
        assert_eq!(Language::from_tag("tr-TR"), Language::Tr);
        assert_eq!(Language::from_tag("TR"), Language::Tr);
        assert_eq!(Language::from_tag("de_DE"), Language::En);
    }

    #[test]
    fn normalization_clamps() {
        let settings = Settings {
            connections: Connections::Fixed(99),
            max_connections: 0,
            ..Settings::default()
        }
        .normalized();
        assert_eq!(settings.connections, Connections::Fixed(32));
        assert_eq!(settings.max_connections, 1);
    }
}
