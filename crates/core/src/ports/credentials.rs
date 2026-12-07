/// Secure secret storage (OS Keychain / Credential Manager / Secret Service) for site login
/// passwords so they are never persisted in SQLite or sent back to the `WebView`.
pub trait CredentialStore: Send + Sync {
    fn get(&self, host: &str, username: &str) -> Option<String>;
    fn set(&self, host: &str, username: &str, password: &str) -> Result<(), String>;
    fn delete(&self, host: &str, username: &str);
}
