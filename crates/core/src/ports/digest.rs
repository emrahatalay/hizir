use crate::domain::HashAlgorithm;

/// Incremental hash.
pub trait Digest: Send {
    fn update(&mut self, data: &[u8]);
    /// Lowercase hex.
    fn finish_hex(self: Box<Self>) -> String;
}

pub trait DigestFactory: Send + Sync {
    fn create(&self, algorithm: HashAlgorithm) -> Box<dyn Digest>;
}
