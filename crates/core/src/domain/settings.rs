use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use url::Url;

use super::{Connections, Header};

/// Time window in which a queue may run (local time, minutes since midnight), on the chosen
/// weekdays. `start > stop` means the window crosses midnight (e.g. 23:00–07:00); the hours
/// after midnight belong to the day it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct QueueWindow {
    pub start_minute: u16,
    pub stop_minute: u16,
    /// Bit 0 = Monday … bit 6 = Sunday. Saved settings without it run every day.
    #[serde(default = "every_day")]
    pub days: u8,
}

pub const MINUTES_PER_DAY: u16 = 24 * 60;
pub const EVERY_DAY: u8 = 0x7f;

const fn every_day() -> u8 {
    EVERY_DAY
}

/// A queue besides the main one (id 0, which uses `max_concurrent` and `queue_window`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Queue {
    /// 1 or more; stored with each download.
    pub id: u32,
    pub name: String,
    pub max_concurrent: u8,
    /// `None` runs whenever it has work.
    pub window: Option<QueueWindow>,
}

impl QueueWindow {
    /// Inside the window on this weekday (0 = Monday)?
    pub const fn is_open(self, minute: u16, weekday: u8) -> bool {
        if !self.contains(minute) {
            return false;
        }
        // After midnight in a window that crosses it: the day it started counts.
        let day = if self.start_minute > self.stop_minute && minute < self.stop_minute {
            (weekday + 6) % 7
        } else {
            weekday % 7
        };
        self.days == 0 || self.days & (1 << day) != 0
    }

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

/// A program run on every finished file (IDM's "virus checker").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct VirusScan {
    pub enabled: bool,
    pub program: String,
    /// `{file}` is replaced by the file's path; without it the path is added at the end.
    pub arguments: String,
}

impl Default for VirusScan {
    fn default() -> Self {
        Self {
            enabled: false,
            program: String::new(),
            arguments: FILE_PLACEHOLDER.to_owned(),
        }
    }
}

const FILE_PLACEHOLDER: &str = "{file}";

impl VirusScan {
    /// The arguments for one file. Double quotes group words; the path is always one argument.
    pub fn arguments_for(&self, file: &str) -> Vec<String> {
        let mut arguments = split_arguments(&self.arguments);
        let mut found = false;
        for argument in &mut arguments {
            if argument.contains(FILE_PLACEHOLDER) {
                *argument = argument.replace(FILE_PLACEHOLDER, file);
                found = true;
            }
        }
        if !found {
            arguments.push(file.to_owned());
        }
        arguments
    }

    pub fn is_active(&self) -> bool {
        self.enabled && !self.program.trim().is_empty()
    }
}

fn split_arguments(line: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;
    for character in line.chars() {
        match character {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    arguments.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        arguments.push(current);
    }
    arguments
}

/// A user name and password for a site: sent as HTTP Basic authentication to the site (and to
/// its subdomains only when prefixed with `*.`), unless the download already brings its own
/// `Authorization`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SiteLogin {
    pub host: String,
    pub username: String,
    /// Write-only when saving settings; cleared to `""` before persisting to SQLite or sending
    /// to the UI, where `has_password` indicates a stored secret in the OS credential store.
    pub password: String,
    pub has_password: bool,
}

impl SiteLogin {
    pub fn normalized_host(&self) -> String {
        self.host.trim().trim_end_matches('.').to_ascii_lowercase()
    }

    pub fn matches(&self, host: &str) -> bool {
        let pattern = self.normalized_host();
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if pattern.is_empty() || host.is_empty() {
            return false;
        }
        if let Some(domain) = pattern.strip_prefix("*.") {
            !domain.is_empty()
                && (host == domain
                    || host
                        .strip_suffix(domain)
                        .is_some_and(|rest| rest.ends_with('.')))
        } else {
            host == pattern
        }
    }

    fn authorization_with(&self, password: &str) -> Header {
        Header {
            name: "Authorization".to_owned(),
            value: format!(
                "Basic {}",
                base64(format!("{}:{password}", self.username).as_bytes())
            ),
        }
    }
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, byte)| n | u32::from(*byte) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A user-defined category: files with these extensions, or from these sites, are listed
/// under it and saved to its folder.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CustomCategory {
    /// Stable key, e.g. `c1`; the sidebar refers to it.
    pub id: String,
    pub name: String,
    /// Without the dot, lower case: `iso`, `img`.
    pub extensions: Vec<String>,
    /// Host names; a subdomain matches too (`example.com` covers `dl.example.com`).
    pub hosts: Vec<String>,
    /// Folder for these files; `None` uses a subfolder named after the category.
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub directory: Option<PathBuf>,
}

impl CustomCategory {
    pub fn matches(&self, file_name: &str, host: Option<&str>) -> bool {
        let extension = file_name
            .rsplit_once('.')
            .map(|(_, extension)| extension.to_ascii_lowercase());
        let by_extension = extension.is_some_and(|extension| {
            self.extensions.iter().any(|wanted| {
                wanted
                    .trim_start_matches('.')
                    .eq_ignore_ascii_case(&extension)
            })
        });
        let by_host = host.is_some_and(|host| {
            let host = host.to_ascii_lowercase();
            self.hosts.iter().any(|wanted| {
                let wanted = wanted.trim().to_ascii_lowercase();
                !wanted.is_empty() && (host == wanted || host.ends_with(&format!(".{wanted}")))
            })
        });
        by_extension || by_host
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
    /// Bytes per hour; once used up, downloads crawl until the hour is over.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub hourly_quota: Option<u64>,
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
    /// Checked before the built-in file type categories.
    pub categories: Vec<CustomCategory>,
    /// Extra queues; the main queue (id 0) is always there.
    pub queues: Vec<Queue>,
    pub virus_scan: VirusScan,
    pub site_logins: Vec<SiteLogin>,
    /// Check for new versions and install them when the app is idle.
    pub auto_update: bool,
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
            hourly_quota: None,
            categorize: true,
            queue_window: None,
            shutdown_when_done: false,
            max_retries: 5,
            capture_browser: true,
            proxy: None,
            confirm_downloads: true,
            show_progress_window: true,
            categories: Vec::new(),
            queues: Vec::new(),
            virus_scan: VirusScan::default(),
            site_logins: Vec::new(),
            auto_update: true,
        }
    }
}

impl Settings {
    /// The request headers for a URL: the download's own, plus the site's login if any.
    pub fn headers_for(&self, url: &Url, headers: &[Header]) -> Vec<Header> {
        self.headers_for_with(url, headers, |_, _| None)
    }

    /// Resolves site-login passwords from `lookup` (the credential store), falling back to an
    /// in-struct password when present in unit tests.
    pub fn headers_for_with(
        &self,
        url: &Url,
        headers: &[Header],
        lookup: impl Fn(&str, &str) -> Option<String>,
    ) -> Vec<Header> {
        let mut headers = headers.to_vec();
        let has_auth = headers
            .iter()
            .any(|header| header.name.eq_ignore_ascii_case("authorization"));
        let login = url
            .host_str()
            .and_then(|host| self.site_logins.iter().find(|login| login.matches(host)));
        if let (false, Some(login)) = (has_auth, login) {
            let password = lookup(&login.normalized_host(), login.username.trim())
                .or_else(|| (!login.password.is_empty()).then(|| login.password.clone()));
            if let Some(password) = password {
                headers.push(login.authorization_with(&password));
            }
        }
        headers
    }

    /// The first custom category this file belongs to.
    pub fn custom_category(&self, file_name: &str, host: Option<&str>) -> Option<&CustomCategory> {
        self.categories
            .iter()
            .find(|category| category.matches(file_name, host))
    }

    /// Clamps user input into safe ranges.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        self.max_connections = self.max_connections.clamp(1, 32);
        self.max_concurrent = self.max_concurrent.clamp(1, 32);
        self.max_per_host = self.max_per_host.clamp(1, 256);
        if let Connections::Fixed(count) = self.connections {
            self.connections = Connections::Fixed(count.clamp(1, 32));
        }
        let windows = self.queue_window.iter_mut().chain(
            self.queues
                .iter_mut()
                .filter_map(|queue| queue.window.as_mut()),
        );
        for window in windows {
            window.start_minute %= MINUTES_PER_DAY;
            window.stop_minute %= MINUTES_PER_DAY;
            window.days &= EVERY_DAY;
        }
        self.hourly_quota = self.hourly_quota.filter(|quota| *quota > 0);
        for queue in &mut self.queues {
            queue.max_concurrent = queue.max_concurrent.clamp(1, 32);
        }
        self.queues.retain(|queue| queue.id != 0);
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
            days: EVERY_DAY,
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
            days: EVERY_DAY,
        };
        assert!(window.contains(23 * 60 + 30));
        assert!(window.contains(60));
        assert!(!window.contains(12 * 60));
        assert_eq!(window.minutes_until_open(22 * 60), 60);
    }

    #[test]
    fn weekdays_limit_the_window() {
        // Friday nights only (bit 4), 23:00–07:00.
        let window = QueueWindow {
            start_minute: 23 * 60,
            stop_minute: 7 * 60,
            days: 1 << 4,
        };
        assert!(window.is_open(23 * 60 + 5, 4), "Friday 23:05");
        assert!(
            window.is_open(60, 5),
            "Saturday 01:00 belongs to Friday night"
        );
        assert!(!window.is_open(23 * 60 + 5, 5), "Saturday 23:05");
        assert!(
            !window.is_open(60, 4),
            "Friday 01:00 belongs to Thursday night"
        );
    }

    #[test]
    fn old_settings_run_every_day() {
        let window: QueueWindow =
            serde_json::from_str(r#"{"startMinute":60,"stopMinute":120}"#).unwrap();
        assert_eq!(window.days, EVERY_DAY);
    }

    #[test]
    fn language_from_tag() {
        assert_eq!(Language::from_tag("tr-TR"), Language::Tr);
        assert_eq!(Language::from_tag("TR"), Language::Tr);
        assert_eq!(Language::from_tag("de_DE"), Language::En);
    }

    #[test]
    fn custom_categories_match_extension_or_site() {
        let category = CustomCategory {
            id: "c1".into(),
            name: "Disk images".into(),
            extensions: vec![".ISO".into(), "img".into()],
            hosts: vec!["releases.example.com".into()],
            directory: None,
        };
        assert!(category.matches("ubuntu.iso", None));
        assert!(category.matches("disk.IMG", Some("other.org")));
        assert!(category.matches("notes.txt", Some("cdn.releases.example.com")));
        assert!(!category.matches("notes.txt", Some("example.com")));
        assert!(!category.matches("iso", None));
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

    #[test]
    fn virus_scan_puts_the_file_where_asked() {
        let scan = VirusScan {
            enabled: true,
            program: "clamscan".into(),
            arguments: r#"--quiet "--log=/tmp/a b.log" {file}"#.into(),
        };
        assert_eq!(
            scan.arguments_for("/d/x y.zip"),
            ["--quiet", "--log=/tmp/a b.log", "/d/x y.zip"]
        );
        let scan = VirusScan {
            arguments: "-s".into(),
            ..scan
        };
        assert_eq!(scan.arguments_for("/f"), ["-s", "/f"]);
        assert!(!VirusScan::default().is_active());
    }

    /// Not a secret: base64 of "Aladdin:open sesame", the example credentials in RFC 7617.
    const RFC_7617_EXAMPLE: &str = "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==";

    #[test]
    fn site_login_adds_basic_auth_for_the_site_and_explicit_wildcards_only() {
        let settings = Settings {
            site_logins: vec![
                SiteLogin {
                    host: "files.example.com".into(),
                    username: "Aladdin".into(),
                    password: "open sesame".into(),
                    has_password: true,
                },
                SiteLogin {
                    host: "*.wild.example.com".into(),
                    username: "Aladdin".into(),
                    password: "open sesame".into(),
                    has_password: true,
                },
            ],
            ..Settings::default()
        };
        let url = |s: &str| Url::parse(s).unwrap();
        // Exact host matches, but an unrequested subdomain of `files.example.com` must NOT receive credentials.
        let exact = settings.headers_for(&url("https://files.example.com/a"), &[]);
        assert_eq!(exact[0].value, RFC_7617_EXAMPLE);
        assert_eq!(
            settings.headers_for(&url("https://untrusted.files.example.com/a"), &[]),
            Vec::new()
        );
        // Explicit `*.wild.example.com` matches both the apex and its subdomains.
        let wild = settings.headers_for(&url("https://cdn.wild.example.com/a"), &[]);
        assert_eq!(wild[0].value, RFC_7617_EXAMPLE);
        let apex = settings.headers_for(&url("https://wild.example.com/a"), &[]);
        assert_eq!(apex[0].value, RFC_7617_EXAMPLE);
        assert_eq!(
            settings.headers_for(&url("https://badfiles.example.com/"), &[]),
            Vec::new()
        );
        let own = [Header {
            name: "authorization".into(),
            value: "Bearer x".into(),
        }];
        assert_eq!(
            settings.headers_for(&url("https://files.example.com/"), &own),
            own
        );
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"a"), "YQ==");
    }
}
