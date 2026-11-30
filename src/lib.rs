//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: Apache-2.0
//===----------------------------------------------------------------------===//

//! Bounded time: every reading is an interval `[earliest, latest]` that
//! contains true UTC, kept as narrow as the host can prove.
//!
//! The application picks exactly one provider. A provider that cannot prove
//! its bound returns a [`TimeError`]; nothing switches to another source.
//!
//! - [`ClockBound`]: the bound a `ClockBound` daemon publishes in shared memory.
//! - [`Chrony`]: chronyd's own error estimate, read over its command port.
//! - [`KernelNtp`]: the maximum error a time daemon writes into the kernel.
//! - [`Assumed`]: a bound the caller asserts, for tests and local mode.
//!
//! Readings ordered in real time never move either bound backwards, and
//! [`commit_wait`] blocks until a timestamp is certainly in the past.
//!
//! ```
//! use std::time::Duration;
//!
//! use basistime::{Assumed, TimeProvider};
//!
//! let provider = Assumed::new(Duration::from_millis(250));
//! let reading = provider.now_interval()?;
//! assert!(reading.earliest <= reading.latest);
//! # Ok::<(), basistime::TimeError>(())
//! ```

mod assumed;
pub mod chrony;
#[cfg(target_os = "linux")]
mod clockbound;
mod error;
#[cfg(target_os = "linux")]
mod kernel;
mod monotonic;
mod provider;
mod time;

pub use assumed::Assumed;
pub use chrony::Chrony;
#[cfg(target_os = "linux")]
pub use clockbound::ClockBound;
pub use error::TimeError;
#[cfg(target_os = "linux")]
pub use kernel::KernelNtp;
pub use provider::{TimeProvider, commit_wait};
pub use time::{ClockReading, Timestamp};
