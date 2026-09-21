// Copyright (c) 2026 Dedalus Labs, Inc. All rights reserved.

//! Microsecond timestamps and the bounded interval every provider returns.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Timestamp in microseconds since Unix epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp(pub i128);

impl Timestamp {
    /// The host wall clock, read once.
    #[expect(
        clippy::expect_used,
        reason = "a system time before the Unix epoch is a hardware failure, and microseconds since the epoch fit in i128"
    )]
    pub(crate) fn now_micros() -> Self {
        let micros = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time before Unix epoch")
            .as_micros();
        Self(i128::try_from(micros).expect("microseconds since the Unix epoch fit in i128"))
    }
}

/// Bounded time reading: `[earliest, latest]` containing true time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockReading {
    /// Earliest possible true time.
    pub earliest: Timestamp,
    /// Latest possible true time.
    pub latest: Timestamp,
}

impl ClockReading {
    /// Width of the uncertainty interval. An inverted interval reads as zero,
    /// and a width beyond `u64::MAX` microseconds saturates.
    #[must_use]
    pub fn uncertainty(&self) -> Duration {
        let delta = (self.latest.0 - self.earliest.0).max(0);
        Duration::from_micros(u64::try_from(delta).unwrap_or(u64::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- Timestamp invariants ---

    /// Invariant: timestamps order by their microsecond value.
    /// Witness: 100 sorts before 200.
    #[test]
    fn invariant_timestamps_order_by_value() {
        let earlier = Timestamp(100);
        let later = Timestamp(200);
        assert!(earlier < later);
        assert!(later > earlier);
    }

    /// Invariant: timestamps with the same value are equal.
    /// Witness: two constructions from 100 compare equal.
    #[test]
    fn invariant_equal_values_are_equal_timestamps() {
        assert_eq!(Timestamp(100), Timestamp(100));
    }

    /// Invariant: copying a timestamp preserves its value.
    /// Witness: the copy compares equal to the original.
    #[test]
    fn invariant_timestamp_copy_preserves_value() {
        let original = Timestamp(12345);
        let copy = original;
        assert_eq!(original, copy);
    }

    /// Invariant: the system clock reads as a plausible present.
    /// Witness: now is after 2020-01-01T00:00:00Z in microseconds.
    #[test]
    fn invariant_now_is_after_2020() {
        let jan_2020_micros: i128 = 1_577_836_800_000_000;
        let now = Timestamp::now_micros();
        assert!(now.0 > jan_2020_micros);
    }

    // --- ClockReading invariants ---

    /// Invariant: an inverted interval reports zero width instead of wrapping.
    /// Witness: earliest 200 and latest 100 yield zero.
    #[test]
    fn invariant_inverted_interval_has_zero_uncertainty() {
        let reading = ClockReading {
            earliest: Timestamp(200),
            latest: Timestamp(100),
        };
        assert_eq!(reading.uncertainty(), Duration::ZERO);
    }

    /// Invariant: width is latest minus earliest in microseconds.
    /// Witness: 1.0s to 1.1s yields 100,000us.
    #[test]
    fn invariant_uncertainty_is_latest_minus_earliest() {
        let reading = ClockReading {
            earliest: Timestamp(1_000_000),
            latest: Timestamp(1_100_000),
        };
        assert_eq!(reading.uncertainty(), Duration::from_millis(100));
    }

    /// Invariant: copying a reading preserves both bounds.
    /// Witness: the copy compares equal to the original.
    #[test]
    fn invariant_reading_copy_preserves_bounds() {
        let original = ClockReading {
            earliest: Timestamp(100),
            latest: Timestamp(200),
        };
        let copy = original;
        assert_eq!(original, copy);
    }
}
