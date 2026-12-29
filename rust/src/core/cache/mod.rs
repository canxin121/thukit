//! Unified Rust-owned cache subsystem.
//!
//! Organizes the two layers of local caching under one clean module:
//! - [`service_cache`]: Two-tier (L1 in-memory `RwLock` + L2 atomic disk JSON)
//!   account- and public-scoped cache with [`crate::read::ReadPolicy`] support.
//! - [`file_store`]: Low-level atomic JSON file cache primitives and runtime
//!   storage helpers.

pub mod file_store;
pub mod service_cache;

pub use file_store::*;
pub use service_cache::{CacheReadError, CacheScope, CacheTier, ServiceCache, ServiceCacheStats};
