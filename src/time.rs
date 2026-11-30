//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: Apache-2.0
//===----------------------------------------------------------------------===//

//! Microsecond timestamps and the bounded interval every provider returns.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::TimeError;

const NANOS_PER_MICRO: i128 = 1_000;

/// Timestamp in microseconds since the Unix epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(pub i128);

/// Bounded time reading: `[earliest, latest]` contains true UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockReading {
    /// Earliest possible true time.
    pub earliest: Timestamp,
    /// Latest possible true time.
    pub latest: Timestamp,
}

impl ClockReading {
    /// Width of the interval. An inverted interval reads as zero, and a width
    /// beyond `u64::MAX` microseconds saturates.
    #[must_use]
    pub fn uncertainty(&self) -> Duration {
        let delta = (self.latest.0 - self.earliest.0).max(0);
        Duration::from_micros(u64::try_from(delta).unwrap_or(u64::MAX))
    }

    /// `now ± half_width`, rounded outward to whole microseconds.
    pub(crate) fn around(now_nanos: i128, half_width: Duration) -> Self {
        let half = i128::try_from(half_width.as_nanos()).unwrap_or(i128::MAX / 2);
        Self::from_nanos(now_nanos - half, now_nanos + half)
    }

    /// Nanosecond bounds rounded outward, so the interval only widens.
    pub(crate) fn from_nanos(earliest: i128, latest: i128) -> Self {
        Self {
            earliest: Timestamp(earliest.div_euclid(NANOS_PER_MICRO)),
            latest: Timestamp(-(-latest).div_euclid(NANOS_PER_MICRO)),
        }
    }

    /// Refuses a reading wider than the caller accepts.
    pub(crate) fn within(self, limit: Duration) -> Result<Self, TimeError> {
        let width = self.uncertainty();
        if width > limit {
            return Err(TimeError::TooUncertain { width, limit });
        }
        Ok(self)
    }
}

/// The host wall clock in nanoseconds since the Unix epoch.
pub(crate) fn system_nanos() -> Result<i128, TimeError> {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| TimeError::Unsynchronized("the system clock reads before the Unix epoch"))?;
    Ok(i128::try_from(since_epoch.as_nanos()).unwrap_or(i128::MAX))
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests fail immediately when a reading is refused")]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// Invariant: the system clock reads as a plausible present.
    /// Witness: now is after 2020-01-01T00:00:00Z.
    #[test]
    fn system_clock_reads_after_2020() {
        let jan_2020_nanos: i128 = 1_577_836_800_000_000_000;
        assert!(system_nanos().unwrap() > jan_2020_nanos);
    }

    /// Invariant: an inverted interval reports zero width instead of wrapping.
    /// Witness: earliest 200 and latest 100 yield zero.
    #[test]
    fn inverted_interval_has_zero_uncertainty() {
        let reading = ClockReading { earliest: Timestamp(200), latest: Timestamp(100) };
        assert_eq!(reading.uncertainty(), Duration::ZERO);
    }

    /// Invariant: a reading wider than the limit is refused with both widths.
    /// Witness: a 2us interval fails a 1us limit and passes a 2us one.
    #[test]
    fn within_refuses_wider_readings() {
        let reading = ClockReading { earliest: Timestamp(0), latest: Timestamp(2) };
        let refused = reading.within(Duration::from_micros(1));
        assert!(matches!(refused, Err(TimeError::TooUncertain { .. })));
        assert_eq!(reading.within(Duration::from_micros(2)).unwrap(), reading);
    }

    /// Invariant: an exact point stays a point when it falls on a microsecond.
    /// Witness: 5000ns with zero width is [5, 5].
    #[test]
    fn around_keeps_whole_microsecond_points() {
        let reading = ClockReading::around(5_000, Duration::ZERO);
        assert_eq!(reading, ClockReading { earliest: Timestamp(5), latest: Timestamp(5) });
    }

    proptest! {
        /// Invariant: rounding to microseconds only widens, so true time stays inside.
        /// Witness: for any instant and half-width, earliest*1000 <= now-h and latest*1000 >= now+h.
        #[test]
        fn around_rounds_outward(now in -(1i128 << 80)..(1i128 << 80), half in 0u64..(1 << 50)) {
            let reading = ClockReading::around(now, Duration::from_nanos(half));
            let half = i128::from(half);
            prop_assert!(reading.earliest.0 * NANOS_PER_MICRO <= now - half);
            prop_assert!(reading.latest.0 * NANOS_PER_MICRO >= now + half);
            prop_assert!(reading.latest.0 * NANOS_PER_MICRO - (now + half) < NANOS_PER_MICRO);
        }
    }
}
