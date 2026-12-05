//! Core of the Hızır download engine.
//!
//! - [`domain`]: pure data and rules.
//! - [`ports`]: traits facing the outside world (adapters live in `hizir-infra`).
//! - [`app`]: use cases: engine, planner, queue.

pub mod app;
pub mod domain;
pub mod ports;
