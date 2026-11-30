//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

//! Bounded time: every reading is an interval `[earliest, latest]` that
//! contains true UTC, kept as narrow as the host can prove.
//!
//! The application configures exactly one [`Provider`], named by where its
//! bound comes from:
//!
//! - [`SharedMemory`]: a bounded-time daemon's interval in shared memory, in
//!   the segment format of the `ClockBound` 2.x daemon.
//! - [`Ntp`]: an NTP daemon's tracking state, read with chronyd's command
//!   protocol.
//! - [`Assumed`]: a bound the caller asserts, for tests and local mode.
//!
//! [`detect`] runs at setup and names the tightest provider the host
//! supports. The application then opens exactly the provider it was
//! configured with. A running provider never switches source: an unhealthy
//! one returns a [`TimeError`].
//!
//! Readings ordered in real time never move either bound backwards, and
//! [`commit_wait`] blocks until a timestamp is certainly in the past.
//!
//! ```
//! use std::time::Duration;
//!
//! use basistime::{AssumedConfig, Provider};
//!
//! let provider = Provider::Assumed(AssumedConfig { max_offset: Duration::from_millis(250) });
//! let reading = provider.open()?.now_interval()?;
//! assert!(reading.earliest <= reading.latest);
//! # Ok::<(), basistime::TimeError>(())
//! ```

mod assumed;
mod config;
mod detect;
mod error;
mod monotonic;
pub mod ntp;
mod provider;
#[cfg(target_os = "linux")]
mod shared_memory;
mod time;

pub use assumed::Assumed;
pub use config::{ConfigError, PROVIDER_VARIABLE};
pub use detect::{
    AssumedConfig, Candidate, Detection, NtpConfig, Probe, Provider, Refusal, SharedMemoryConfig,
    Sync, Undetected, detect,
};
pub use error::TimeError;
pub use ntp::Ntp;
pub use provider::{TimeProvider, commit_wait};
#[cfg(target_os = "linux")]
pub use shared_memory::SharedMemory;
pub use time::{ClockReading, Timestamp};
