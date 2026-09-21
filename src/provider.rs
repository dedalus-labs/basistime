// Copyright (c) 2026 Dedalus Labs, Inc. All rights reserved.

//! The provider contract and the commit-wait built on it.

use std::time::Duration;

use crate::{ClockReading, TimeError, Timestamp};

/// Sleep between readings while a commit timestamp is still inside the
/// uncertainty window. Short enough that a wait ends within one slice of the
/// window closing.
const COMMIT_WAIT_SLEEP: Duration = Duration::from_micros(10);

/// Bounded-time provider trait.
pub trait TimeProvider: Send + Sync {
    /// Returns `[earliest, latest]` interval containing true time.
    fn now_interval(&self) -> Result<ClockReading, TimeError>;

    /// Whether the provider is healthy.
    fn healthy(&self) -> bool;

    /// Provider name for logging.
    fn name(&self) -> &'static str;
}

/// Block until `earliest > commit_ts`.
///
/// Spin-sleeps until the commit timestamp is certainly in the past.
/// For async, wrap in `spawn_blocking`.
pub fn commit_wait<P: TimeProvider + ?Sized>(
    provider: &P,
    commit_ts: Timestamp,
) -> Result<(), TimeError> {
    loop {
        let reading = provider.now_interval()?;
        if reading.earliest.0 > commit_ts.0 {
            return Ok(());
        }
        std::thread::sleep(COMMIT_WAIT_SLEEP);
    }
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "tests fail immediately when a reading is refused"
)]
mod tests {
    use super::*;
    use crate::AssumedBound;

    /// Invariant: a commit timestamp already in the past needs no wait.
    /// Witness: waiting on timestamp zero returns Ok.
    #[test]
    fn invariant_commit_wait_returns_immediately_for_past() {
        let provider = AssumedBound::new(Duration::from_millis(100));
        let past = Timestamp(0);
        let result = commit_wait(&provider, past);
        assert!(result.is_ok());
    }

    /// Invariant: waiting on the current `latest` blocks until the uncertainty
    /// window passes.
    /// Witness: with a 10ms offset the wait takes at least 5ms of real time.
    #[test]
    fn invariant_commit_wait_blocks_until_past() {
        let provider = AssumedBound::new(Duration::from_millis(10));
        let reading = provider.now_interval().unwrap();
        let start = std::time::Instant::now();
        let result = commit_wait(&provider, reading.latest);
        let elapsed = start.elapsed();
        assert!(result.is_ok());
        assert!(elapsed >= Duration::from_millis(5));
    }
}
