//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

//! Failures a provider reports instead of an interval.

use std::time::Duration;

use thiserror::Error;

/// Why a provider returned no interval.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum TimeError {
    /// The source says it does not track UTC. The text names the failed check.
    #[error("the time source is not synchronized: {0}")]
    Unsynchronized(&'static str),

    /// The source proves an interval wider than the caller accepts.
    #[error("the time source proves {width:?}, wider than the {limit:?} limit")]
    TooUncertain {
        /// Width the source proved.
        width: Duration,
        /// Widest interval the caller accepts.
        limit: Duration,
    },

    /// The source's interval is inverted or ends before a bound it already proved.
    #[error("the time source returned an interval that cannot contain true time")]
    EmptyInterval,

    /// The source could not be reached.
    #[error("the time source could not be read: {0}")]
    Io(#[from] std::io::Error),

    /// The source answered with something other than the reply it owes.
    #[error("the time source sent a malformed reply: {0}")]
    Protocol(&'static str),

    /// The shared-memory segment could not be read. Its error carries no `Display`, so it shows as `Debug`.
    #[cfg(target_os = "linux")]
    #[error("the shared-memory segment could not be read: {0:?}")]
    SharedMemory(clock_bound_client::ClockBoundError),
}
