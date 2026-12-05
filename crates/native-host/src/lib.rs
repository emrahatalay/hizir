//! Shared pieces of the browser bridge.
//!
//! ```text
//! extension ──native messaging (stdio)──▶ hizir-native-host ──TCP 127.0.0.1 + token──▶ app
//! ```
//!
//! The desktop app writes `ipc.json` (port + random token) into its data directory; the native
//! host reads it, connects and forwards one request per line. The token keeps other local users
//! and web pages (DNS rebinding) from injecting downloads.

pub mod discovery;
pub mod framing;
pub mod install;
pub mod protocol;

/// Name the extension uses with `chrome.runtime.sendNativeMessage`.
pub const HOST_NAME: &str = "app.hizir.native";

/// Tauri bundle identifier; the app data directory is named after it.
pub const APP_IDENTIFIER: &str = "app.hizir.desktop";
