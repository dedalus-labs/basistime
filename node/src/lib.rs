//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

//! The Node binding of basistime: `open(config).now()` and `now()`.
//!
//! A failure throws an `Error` whose `code` names the `TimeError` variant, or
//! `ConfigError` for a configuration that names no provider.

use std::sync::OnceLock;

use basistime::{ClockReading, Provider, TimeError, TimeProvider};
use napi::bindgen_prelude::BigInt;
use napi_derive::napi;

/// The process's clock, opened from `BASISTIME_PROVIDER` on first use and never replaced.
static PROCESS_CLOCK: OnceLock<Clock> = OnceLock::new();

/// A thrown `Error` whose `code` is the failure's kind.
type Failure = napi::Error<String>;

/// An interval containing true UTC, in nanoseconds since the Unix epoch.
#[napi(object)]
pub struct Interval {
    pub earliest_ns: BigInt,
    pub latest_ns: BigInt,
    pub half_width_ns: BigInt,
    pub provider: String,
}

/// An open provider.
#[napi]
pub struct Clock(Box<dyn TimeProvider>);

#[napi]
impl Clock {
    /// Reads one interval.
    #[napi]
    pub fn now(&self) -> Result<Interval, Failure> {
        let reading = self.0.now_interval().map_err(|error| throw(&error))?;
        Ok(interval(reading, self.0.name()))
    }
}

fn interval(reading: ClockReading, provider: &str) -> Interval {
    let nanos = |micros: i128| BigInt::from(micros * 1_000);
    Interval {
        earliest_ns: nanos(reading.earliest.0),
        latest_ns: nanos(reading.latest.0),
        half_width_ns: BigInt::from((reading.latest.0 - reading.earliest.0) * 500),
        provider: provider.to_owned(),
    }
}

fn throw(error: &TimeError) -> Failure {
    napi::Error::new(error.kind().to_owned(), error.to_string())
}

fn open_provider(provider: Result<Provider, basistime::ConfigError>) -> Result<Clock, Failure> {
    let provider =
        provider.map_err(|error| napi::Error::new("ConfigError".to_owned(), error.to_string()))?;
    Ok(Clock(provider.open().map_err(|error| throw(&error))?))
}

/// Opens the provider a configuration line names, such as `"ntp,max_uncertainty_us=10000"`.
#[napi]
pub fn open(config: String) -> Result<Clock, Failure> {
    open_provider(config.parse())
}

/// Reads one interval from the provider `BASISTIME_PROVIDER` names.
#[napi]
pub fn now() -> Result<Interval, Failure> {
    if let Some(clock) = PROCESS_CLOCK.get() {
        return clock.now();
    }
    let opened = open_provider(Provider::from_env())?;
    PROCESS_CLOCK.get_or_init(|| opened).now()
}
