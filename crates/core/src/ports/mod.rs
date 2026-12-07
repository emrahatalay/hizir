//! Boundary to the outside world: the small, focused traits the engine needs.
//! Each trait has a test double or more than one implementation.

mod clock;
mod credentials;
mod digest;
mod events;
mod fetcher;
mod media;
mod page;
mod rate;
mod storage;
mod store;

pub use clock::Clock;
pub use credentials::CredentialStore;
pub use digest::{Digest, DigestFactory};
pub use events::EventSink;
pub use fetcher::{ByteStream, Fetcher};
pub use media::{MediaJobStore, MediaResolver, Muxer};
pub use page::PageSource;
pub use rate::{RateLimiter, RateLimiterFactory};
pub use storage::{FileSink, Storage};
pub use store::StateStore;
