//! SHA-256 and MD5 behind the core's `Digest` port.

use hizir_core::{
    domain::HashAlgorithm,
    ports::{Digest, DigestFactory},
};
use md5::Md5;
use sha2::{Digest as _, Sha256};

struct Hasher<D>(D);

impl<D: sha2::Digest + Send> Digest for Hasher<D> {
    fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    fn finish_hex(self: Box<Self>) -> String {
        use std::fmt::Write as _;
        self.0
            .finalize()
            .iter()
            .fold(String::with_capacity(64), |mut hex, byte| {
                let _ = write!(hex, "{byte:02x}");
                hex
            })
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct StandardDigests;

impl DigestFactory for StandardDigests {
    fn create(&self, algorithm: HashAlgorithm) -> Box<dyn Digest> {
        match algorithm {
            HashAlgorithm::Sha256 => Box::new(Hasher(Sha256::new())),
            HashAlgorithm::Md5 => Box::new(Hasher(Md5::new())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vectors() {
        let mut sha = StandardDigests.create(HashAlgorithm::Sha256);
        sha.update(b"ab");
        sha.update(b"c");
        assert_eq!(
            sha.finish_hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let mut md5 = StandardDigests.create(HashAlgorithm::Md5);
        md5.update(b"abc");
        assert_eq!(md5.finish_hex(), "900150983cd24fb0d6963f7d28e17f72");
    }
}
