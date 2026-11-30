//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: Apache-2.0
//===----------------------------------------------------------------------===//

//! The provider contract and the commit-wait built on it.

use std::time::Duration;

use crate::{ClockReading, TimeError, Timestamp};

/// A source of bounded time.
pub trait TimeProvider: Send + Sync {
    /// Returns `[earliest, latest]` containing true UTC, or why it cannot.
    ///
    /// Readings ordered in real time never move either bound backwards.
    fn now_interval(&self) -> Result<ClockReading, TimeError>;

    /// Whether a reading would succeed now.
    fn healthy(&self) -> bool {
        self.now_interval().is_ok()
    }

    /// Provider name for logs.
    fn name(&self) -> &'static str;
}

/// Blocks until `earliest > commit_ts`, so `commit_ts` is certainly in the past.
///
/// For async callers, run it in `spawn_blocking`.
pub fn commit_wait<P: TimeProvider + ?Sized>(
    provider: &P,
    commit_ts: Timestamp,
) -> Result<(), TimeError> {
    loop {
        let reading = provider.now_interval()?;
        if reading.earliest > commit_ts {
            return Ok(());
        }
        // `earliest` advances with real time, so the remaining gap is the shortest useful sleep.
        std::thread::sleep(remaining(reading.earliest, commit_ts));
    }
}

fn remaining(earliest: Timestamp, commit_ts: Timestamp) -> Duration {
    let micros = commit_ts.0 - earliest.0 + 1;
    Duration::from_micros(u64::try_from(micros).unwrap_or(u64::MAX))
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests fail immediately when a reading is refused")]
mod tests {
    use super::*;
    use crate::Assumed;

    /// Invariant: a commit timestamp already in the past needs no wait.
    /// Witness: waiting on timestamp zero returns at once.
    #[test]
    fn past_commit_returns_immediately() {
        let provider = Assumed::new(Duration::from_millis(100));
        assert!(commit_wait(&provider, Timestamp(0)).is_ok());
    }

    /// Invariant: waiting on the current `latest` lasts until the interval passes it.
    /// Witness: with a 10ms bound the wait takes at least 19ms, and the next earliest is past it.
    #[test]
    fn commit_wait_outlasts_the_interval() {
        let provider = Assumed::new(Duration::from_millis(10));
        let reading = provider.now_interval().unwrap();
        let start = std::time::Instant::now();
        commit_wait(&provider, reading.latest).unwrap();
        assert!(start.elapsed() >= Duration::from_millis(19));
        assert!(provider.now_interval().unwrap().earliest > reading.latest);
    }

    /// Invariant: the sleep covers the gap plus one microsecond, so one more read can pass.
    /// Witness: earliest 10 and commit 15 sleep 6us.
    #[test]
    fn remaining_covers_the_gap() {
        assert_eq!(remaining(Timestamp(10), Timestamp(15)), Duration::from_micros(6));
    }
}
