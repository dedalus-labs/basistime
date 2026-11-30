//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

//! The interval a bounded-time daemon publishes in shared memory, read in
//! the segment format of the `ClockBound` 2.x daemon (`/var/run/clockbound/shm0`).

use std::cell::RefCell;
use std::time::Duration;

use clock_bound_client::{ClockBoundClient, ClockStatus};

use crate::monotonic::Monotonic;
use crate::{ClockReading, TimeError, TimeProvider};

thread_local! {
    // The client maps the segment through pointers that cannot cross threads, so each thread maps its own.
    static CLIENT: RefCell<Option<ClockBoundClient>> = const { RefCell::new(None) };
}

/// Reads the interval a local bounded-time daemon publishes in shared memory.
///
/// Refuses readings while the daemon reports an unknown or disrupted clock.
/// A free-running clock keeps a growing but sound bound, so it is accepted
/// until it exceeds `max_uncertainty`.
#[derive(Debug)]
pub struct SharedMemory {
    max_uncertainty: Duration,
    monotonic: Monotonic,
}

impl SharedMemory {
    /// Maps the daemon's segment at its default path, failing if the daemon never wrote it.
    pub fn open(max_uncertainty: Duration) -> Result<Self, TimeError> {
        CLIENT.with_borrow_mut(|slot| client(slot).map(drop))?;
        Ok(Self { max_uncertainty, monotonic: Monotonic::new() })
    }
}

impl TimeProvider for SharedMemory {
    fn now_interval(&self) -> Result<ClockReading, TimeError> {
        self.monotonic.read(read_daemon)?.within(self.max_uncertainty)
    }

    fn name(&self) -> &'static str {
        "shared-memory"
    }
}

fn client(slot: &mut Option<ClockBoundClient>) -> Result<&mut ClockBoundClient, TimeError> {
    match slot {
        Some(client) => Ok(client),
        None => Ok(slot.insert(ClockBoundClient::new().map_err(TimeError::SharedMemory)?)),
    }
}

fn read_daemon() -> Result<ClockReading, TimeError> {
    let window =
        CLIENT.with_borrow_mut(|slot| client(slot)?.now().map_err(TimeError::SharedMemory))?;
    accept(window.clock_status)?;
    let earliest = nanos(window.earliest.tv_sec(), window.earliest.tv_nsec());
    let latest = nanos(window.latest.tv_sec(), window.latest.tv_nsec());
    Ok(ClockReading::from_nanos(earliest, latest))
}

fn accept(status: ClockStatus) -> Result<(), TimeError> {
    match status {
        ClockStatus::Synchronized | ClockStatus::FreeRunning => Ok(()),
        ClockStatus::Unknown => {
            Err(TimeError::Unsynchronized("the daemon reports an unknown clock"))
        }
        ClockStatus::Disrupted => {
            Err(TimeError::Unsynchronized("the daemon reports a clock disruption"))
        }
    }
}

fn nanos(seconds: i64, nanos: i64) -> i128 {
    i128::from(seconds) * 1_000_000_000 + i128::from(nanos)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Invariant: only statuses whose bound the daemon stands behind are accepted.
    /// Witness: synchronized and free-running pass, unknown and disrupted fail.
    #[test]
    fn only_trusted_statuses_pass() {
        assert!(accept(ClockStatus::Synchronized).is_ok());
        assert!(accept(ClockStatus::FreeRunning).is_ok());
        assert!(matches!(accept(ClockStatus::Unknown), Err(TimeError::Unsynchronized(_))));
        assert!(matches!(accept(ClockStatus::Disrupted), Err(TimeError::Unsynchronized(_))));
    }
}
