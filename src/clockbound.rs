// Copyright (c) 2026 Dedalus Labs, Inc. All rights reserved.

//! `ClockBound` daemon backend.
//!
//! Integrates with the open-source `ClockBound` daemon (NTP/PTP/VMClock).
//! Best accuracy on hosts with PHC/Time Sync. Works anywhere the daemon runs
//! and has a disciplined time source.

use std::time::Duration;

use clock_bound::client::{
    CLOCKBOUND_SHM_CLIENT_DEFAULT_PATH, ClockBoundClient, ClockStatus, VMCLOCK_SHM_DEFAULT_PATH,
};

use crate::{ClockReading, TimeError, TimeProvider, Timestamp};

/// `ClockBound`-backed provider.
///
/// Requires the `ClockBound` daemon running locally.
pub struct ClockBound {
    /// Shared-memory client, serialized because the daemon's snapshot read is
    /// not reentrant.
    client: std::sync::Mutex<ClockBoundClient>,
    /// Widest interval the caller accepts. A wider reading fails the read.
    max_uncertainty: Duration,
    /// If true, treat `FreeRunning` status as unhealthy.
    strict_sync: bool,
}

// SAFETY: ClockBoundClient holds shared-memory pointers that are not marked Send/Sync.
// The client is only reached through the `Mutex`, and the mapped memory is read-only from
// this side (timestamp snapshots are consumed). This lets ClockBound serve as a
// `dyn TimeProvider` (which requires Send + Sync) in multi-threaded runtimes.
#[expect(unsafe_code, reason = "the Mutex is the only path to the client")]
unsafe impl Send for ClockBound {}
#[expect(unsafe_code, reason = "the Mutex is the only path to the client")]
unsafe impl Sync for ClockBound {}

impl ClockBound {
    /// Build provider using `ClockBound` default shared-memory paths.
    ///
    /// `strict_sync` rejects `FreeRunning` status. Both modes reject `Unknown`
    /// and `Disrupted`, and both fail `now_interval` with
    /// [`TimeError::Unhealthy`] when uncertainty exceeds `max_uncertainty`.
    pub fn from_default_paths(
        max_uncertainty: Duration,
        strict_sync: bool,
    ) -> Result<Self, TimeError> {
        let client = ClockBoundClient::new_with_paths(
            CLOCKBOUND_SHM_CLIENT_DEFAULT_PATH,
            VMCLOCK_SHM_DEFAULT_PATH,
        )
        .map_err(TimeError::ClockBound)?;
        Ok(Self {
            client: std::sync::Mutex::new(client),
            max_uncertainty,
            strict_sync,
        })
    }
}

/// Convert sec/nsec pair to microseconds.
fn sec_nsec_to_micros(sec: i64, nsec: i64) -> i128 {
    i128::from(sec) * 1_000_000 + i128::from(nsec) / 1_000
}

impl TimeProvider for ClockBound {
    #[expect(
        clippy::expect_used,
        reason = "a poisoned mutex means a prior panic corrupted the client"
    )]
    fn now_interval(&self) -> Result<ClockReading, TimeError> {
        let mut client = self.client.lock().expect("lock poisoned");
        let result = client.now().map_err(TimeError::ClockBound)?;

        match result.clock_status {
            ClockStatus::Synchronized => {}
            ClockStatus::FreeRunning if !self.strict_sync => {}
            ClockStatus::FreeRunning => {
                return Err(TimeError::Unhealthy("clock free-running (not synced)"));
            }
            ClockStatus::Disrupted => {
                return Err(TimeError::Unhealthy("clock disrupted"));
            }
            ClockStatus::Unknown => {
                return Err(TimeError::Unhealthy("clock status unknown"));
            }
        }

        let reading = ClockReading {
            earliest: Timestamp(sec_nsec_to_micros(
                result.earliest.tv_sec(),
                result.earliest.tv_nsec(),
            )),
            latest: Timestamp(sec_nsec_to_micros(
                result.latest.tv_sec(),
                result.latest.tv_nsec(),
            )),
        };

        if reading.latest.0 < reading.earliest.0 {
            return Err(TimeError::EmptyInterval);
        }

        if reading.uncertainty() > self.max_uncertainty {
            return Err(TimeError::Unhealthy("uncertainty exceeded"));
        }

        Ok(reading)
    }

    fn healthy(&self) -> bool {
        self.now_interval().is_ok()
    }

    fn name(&self) -> &'static str {
        "clockbound"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Invariant: startup fails closed when the daemon's shared memory is
    /// absent.
    /// Witness: on a host without the daemon the constructor returns
    /// `TimeError::ClockBound`. On a host that runs it, the provider reports
    /// its name.
    #[test]
    fn invariant_missing_daemon_fails_construction() {
        let result = ClockBound::from_default_paths(Duration::from_millis(500), true);
        if let Ok(provider) = result {
            assert_eq!(provider.name(), "clockbound");
            return;
        }
        assert!(matches!(result, Err(TimeError::ClockBound(_))));
    }
}
