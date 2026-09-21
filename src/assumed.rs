// Copyright (c) 2026 Dedalus Labs, Inc. All rights reserved.

//! A provider that trusts the local clock to within a fixed offset.

use std::time::Duration;

use crate::{ClockReading, TimeError, TimeProvider, Timestamp};

/// Assumed clock error bound with fixed max offset.
///
/// Returns `[now - offset, now + offset]`. The caller asserts that the local
/// clock is within `max_offset` of true time. Use it where no `ClockBound`
/// daemon runs.
#[derive(Debug, Clone)]
pub struct AssumedBound {
    /// Asserted distance of the local clock from true time, applied on both
    /// sides of every reading.
    max_offset: Duration,
}

impl AssumedBound {
    /// Create provider with assumed max offset (e.g., 250ms).
    #[must_use]
    pub const fn new(max_offset: Duration) -> Self {
        Self { max_offset }
    }
}

impl TimeProvider for AssumedBound {
    #[expect(
        clippy::cast_possible_wrap,
        reason = "Duration::as_micros never exceeds i128::MAX"
    )]
    fn now_interval(&self) -> Result<ClockReading, TimeError> {
        let now = Timestamp::now_micros();
        let offset = self.max_offset.as_micros() as i128;
        Ok(ClockReading {
            earliest: Timestamp(now.0 - offset),
            latest: Timestamp(now.0 + offset),
        })
    }

    fn healthy(&self) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        "assumed-bound"
    }
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "tests fail immediately when a reading is refused"
)]
mod tests {
    use super::*;

    /// Invariant: the assumed interval is symmetric around now.
    /// Witness: a 100ms offset yields a width of 200ms within a millisecond.
    #[test]
    fn invariant_assumed_interval_is_symmetric() {
        let provider = AssumedBound::new(Duration::from_millis(100));
        let reading = provider.now_interval().unwrap();

        let uncertainty = reading.uncertainty();
        assert!(uncertainty >= Duration::from_millis(199));
        assert!(uncertainty <= Duration::from_millis(201));
    }

    /// Invariant: an assumed bound has no daemon to lose, so it is always
    /// healthy.
    /// Witness: `healthy` returns true.
    #[test]
    fn invariant_assumed_bound_is_always_healthy() {
        let provider = AssumedBound::new(Duration::from_millis(250));
        assert!(provider.healthy());
    }

    /// Invariant: the provider name is stable for logs and receipts.
    /// Witness: `name` returns the fixed string.
    #[test]
    fn invariant_assumed_bound_name_is_stable() {
        let provider = AssumedBound::new(Duration::from_millis(250));
        assert_eq!(provider.name(), "assumed-bound");
    }

    /// Invariant: a zero offset collapses the interval to a point.
    /// Witness: earliest equals latest and the width is zero.
    #[test]
    fn invariant_zero_offset_collapses_to_a_point() {
        let provider = AssumedBound::new(Duration::ZERO);
        let reading = provider.now_interval().unwrap();
        assert_eq!(reading.uncertainty(), Duration::ZERO);
        assert_eq!(reading.earliest, reading.latest);
    }

    /// Invariant: the width scales linearly with the offset.
    /// Witness: a 10s offset yields a width of 20s within a second.
    #[test]
    fn invariant_uncertainty_is_twice_the_offset() {
        let provider = AssumedBound::new(Duration::from_secs(10));
        let reading = provider.now_interval().unwrap();
        assert!(reading.uncertainty() >= Duration::from_secs(19));
        assert!(reading.uncertainty() <= Duration::from_secs(21));
    }

    /// Invariant: the interval contains the wall clock reading taken around it.
    /// Witness: earliest is at or before a reading taken first, and latest is
    /// at or after a reading taken afterwards.
    #[test]
    fn invariant_interval_contains_now() {
        let provider = AssumedBound::new(Duration::from_millis(100));
        let before = Timestamp::now_micros();
        let reading = provider.now_interval().unwrap();
        let after = Timestamp::now_micros();

        assert!(reading.earliest.0 <= before.0);
        assert!(reading.latest.0 >= after.0);
    }

    /// Invariant: successive readings never move earliest backwards.
    /// Witness: the second reading's earliest is at or after the first's.
    #[test]
    fn invariant_earliest_is_monotonic() {
        let provider = AssumedBound::new(Duration::from_millis(100));
        let first = provider.now_interval().unwrap();
        std::thread::sleep(Duration::from_millis(10));
        let second = provider.now_interval().unwrap();
        assert!(second.earliest.0 >= first.earliest.0);
    }
}
