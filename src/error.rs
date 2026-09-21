// Copyright (c) 2026 Dedalus Labs, Inc. All rights reserved.

//! Failures a provider reports instead of an interval.

use thiserror::Error;

/// Time source errors.
#[derive(Debug, Error)]
pub enum TimeError {
    /// Source unhealthy or unavailable. The text names the failed check.
    #[error("time source unhealthy: {0}")]
    Unhealthy(&'static str),

    /// Invalid interval (earliest > latest).
    #[error("empty interval")]
    EmptyInterval,

    /// `ClockBound` daemon error. The client's error type implements neither
    /// `Display` nor `Error`, so it is carried by value and shown as `Debug`.
    #[error("clockbound: {0:?}")]
    ClockBound(clock_bound::client::ClockBoundError),
}
