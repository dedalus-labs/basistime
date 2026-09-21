// Copyright (c) 2026 Dedalus Labs, Inc. All rights reserved.

//! Bounded-time provider with a `TrueTime`-style API.
//!
//! Returns time as an interval `[earliest, latest]` with bounded uncertainty.
//! Enables commit-wait and safe time-based validation.
//!
//! # Backends
//!
//! - [`AssumedBound`]: Fixed max offset (e.g., 250-500ms). Portable for dev/test.
//! - [`clockbound::ClockBound`]: Integrates with the open-source `ClockBound`
//!   daemon (NTP/PTP/VMClock). Best accuracy on PHC/Time Sync setups (e.g.,
//!   Nitro + PHC), but works anywhere the daemon runs and has a disciplined
//!   time source.
//!
//! # Guidance
//!
//! - Always enforce a maximum acceptable uncertainty and fail-stop when exceeded.
//! - Commit-wait until `earliest > commit_ts` to ensure external consistency.
//! - `ClockBound` provides a `TrueTime`-shaped interval. Correctness comes from
//!   the caller's enforcement of the bound.
//!
//! # Example
//!
//! ```
//! use std::time::Duration;
//!
//! use realoj::{AssumedBound, TimeProvider};
//!
//! let provider = AssumedBound::new(Duration::from_millis(250));
//! let reading = provider.now_interval().unwrap();
//! assert!(reading.earliest <= reading.latest);
//! ```

mod assumed;
pub mod clockbound;
mod error;
mod provider;
mod time;

pub use assumed::AssumedBound;
pub use error::TimeError;
pub use provider::{TimeProvider, commit_wait};
pub use time::{ClockReading, Timestamp};
