//! Credential store adapters: an in-memory store for tests/headless runs, and the OS credential
//! store (`SystemCredentialStore`: macOS Keychain via `security-framework`, Windows DPAPI,
//! Linux `secret-tool` / Secret Service with an owner-only `0600` fallback file).

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use hizir_core::ports::CredentialStore;

#[cfg(all(unix, not(target_os = "macos")))]
const SERVICE: &str = "app.hizir.desktop.site-login";
#[cfg(target_os = "macos")]
const MACOS_SERVICE: &str = "app.hizir.desktop.site-login";

fn account_key(host: &str, username: &str) -> String {
    format!("{}\t{}", host.trim().to_ascii_lowercase(), username.trim())
}

/// Ephemeral in-memory credential store used by tests and the stateless CLI.
#[derive(Debug, Default)]
pub struct MemoryCredentialStore {
    entries: Mutex<HashMap<String, String>>,
}

impl CredentialStore for MemoryCredentialStore {
    fn get(&self, host: &str, username: &str) -> Option<String> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&account_key(host, username))
            .cloned()
    }

    fn set(&self, host: &str, username: &str, password: &str) -> Result<(), String> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(account_key(host, username), password.to_owned());
        Ok(())
    }

    fn delete(&self, host: &str, username: &str) {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&account_key(host, username));
    }
}

/// Operating-system backed credential store with an in-memory read cache so HTTP workers never
/// block on keychain IPC after the first lookup.
#[derive(Debug)]
pub struct SystemCredentialStore {
    #[allow(dead_code)]
    data_dir: PathBuf,
    cache: Mutex<HashMap<String, Option<String>>>,
}

impl SystemCredentialStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            cache: Mutex::new(HashMap::new()),
        }
    }
}

impl CredentialStore for SystemCredentialStore {
    fn get(&self, host: &str, username: &str) -> Option<String> {
        let key = account_key(host, username);
        if let Some(cached) = self
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .cloned()
        {
            return cached;
        }
        let loaded = platform::get(&self.data_dir, &key);
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, loaded.clone());
        loaded
    }

    fn set(&self, host: &str, username: &str, password: &str) -> Result<(), String> {
        let key = account_key(host, username);
        platform::set(&self.data_dir, &key, password)?;
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, Some(password.to_owned()));
        Ok(())
    }

    fn delete(&self, host: &str, username: &str) {
        let key = account_key(host, username);
        platform::delete(&self.data_dir, &key);
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, None);
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::path::Path;

    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };

    use super::MACOS_SERVICE;

    pub fn get(_data_dir: &Path, account: &str) -> Option<String> {
        let bytes = get_generic_password(MACOS_SERVICE, account).ok()?;
        String::from_utf8(bytes).ok()
    }

    pub fn set(_data_dir: &Path, account: &str, password: &str) -> Result<(), String> {
        set_generic_password(MACOS_SERVICE, account, password.as_bytes())
            .map_err(|error| error.to_string())
    }

    pub fn delete(_data_dir: &Path, account: &str) {
        let _ = delete_generic_password(MACOS_SERVICE, account);
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::{
        collections::HashMap,
        fs,
        io::Write,
        os::windows::process::CommandExt,
        path::Path,
        process::{Command, Stdio},
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const FILE: &str = "credentials.dpapi.json";

    fn load_map(data_dir: &Path) -> HashMap<String, String> {
        fs::read_to_string(data_dir.join(FILE))
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    fn save_map(data_dir: &Path, map: &HashMap<String, String>) -> Result<(), String> {
        fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
        let json = serde_json::to_vec(map).map_err(|error| error.to_string())?;
        fs::write(data_dir.join(FILE), json).map_err(|error| error.to_string())
    }

    fn run_ps(script: &str, input: &str) -> Result<String, String> {
        let mut child = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| error.to_string())?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(input.as_bytes())
                .map_err(|error| error.to_string())?;
        }
        let output = child
            .wait_with_output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            return Err("DPAPI credential helper failed".into());
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    pub fn get(data_dir: &Path, account: &str) -> Option<String> {
        let encrypted = load_map(data_dir).remove(account)?;
        run_ps(
            "$s = [Console]::In.ReadToEnd().Trim() | ConvertTo-SecureString; \
             [Console]::Out.Write([System.Net.NetworkCredential]::new('', $s).Password)",
            &encrypted,
        )
        .ok()
    }

    pub fn set(data_dir: &Path, account: &str, password: &str) -> Result<(), String> {
        let encrypted = run_ps(
            "$p = [Console]::In.ReadToEnd(); \
             $s = ConvertTo-SecureString $p -AsPlainText -Force; \
             ConvertFrom-SecureString $s",
            password,
        )?;
        let mut map = load_map(data_dir);
        map.insert(account.to_owned(), encrypted);
        save_map(data_dir, &map)
    }

    pub fn delete(data_dir: &Path, account: &str) {
        let mut map = load_map(data_dir);
        if map.remove(account).is_some() {
            let _ = save_map(data_dir, &map);
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use std::{
        collections::HashMap,
        fs,
        io::Write,
        os::unix::fs::OpenOptionsExt,
        path::Path,
        process::{Command, Stdio},
    };

    use super::SERVICE;

    const FALLBACK_FILE: &str = "credentials.json";

    pub fn get(data_dir: &Path, account: &str) -> Option<String> {
        if let Ok(output) = Command::new("secret-tool")
            .args(["lookup", "service", SERVICE, "account", account])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            && output.status.success()
        {
            let secret = String::from_utf8_lossy(&output.stdout).into_owned();
            if !secret.is_empty() {
                return Some(secret);
            }
        }
        load_fallback(data_dir).remove(account)
    }

    pub fn set(data_dir: &Path, account: &str, password: &str) -> Result<(), String> {
        if let Ok(mut child) = Command::new("secret-tool")
            .args([
                "store",
                "--label=Hizir site login",
                "service",
                SERVICE,
                "account",
                account,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            let wrote = child
                .stdin
                .take()
                .is_some_and(|mut stdin| stdin.write_all(password.as_bytes()).is_ok());
            if wrote && child.wait().is_ok_and(|status| status.success()) {
                return Ok(());
            }
        }
        let mut map = load_fallback(data_dir);
        map.insert(account.to_owned(), password.to_owned());
        save_fallback(data_dir, &map)
    }

    pub fn delete(data_dir: &Path, account: &str) {
        let _ = Command::new("secret-tool")
            .args(["clear", "service", SERVICE, "account", account])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let mut map = load_fallback(data_dir);
        if map.remove(account).is_some() {
            let _ = save_fallback(data_dir, &map);
        }
    }

    fn load_fallback(data_dir: &Path) -> HashMap<String, String> {
        fs::read_to_string(data_dir.join(FALLBACK_FILE))
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    fn save_fallback(data_dir: &Path, map: &HashMap<String, String>) -> Result<(), String> {
        fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
        let path = data_dir.join(FALLBACK_FILE);
        let temp = data_dir.join("credentials.json.tmp");
        let _ = fs::remove_file(&temp);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
            .map_err(|error| error.to_string())?;
        let json = serde_json::to_vec(map).map_err(|error| error.to_string())?;
        file.write_all(&json).map_err(|error| error.to_string())?;
        fs::rename(temp, path).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_credentials_store_lookup_and_delete() {
        let store = MemoryCredentialStore::default();
        assert_eq!(store.get("Files.Example.com", "alice"), None);
        store.set("Files.Example.com", "alice", "s3cr3t").unwrap();
        assert_eq!(
            store.get("files.example.com", "alice").as_deref(),
            Some("s3cr3t")
        );
        store.delete("files.example.com", "alice");
        assert_eq!(store.get("files.example.com", "alice"), None);
    }
}
