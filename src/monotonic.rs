//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: Apache-2.0
//===----------------------------------------------------------------------===//

//! Keeps readings that are ordered in real time from moving backwards.

use std::sync::atomic::{AtomicI64, Ordering};

use crate::{ClockReading, TimeError, Timestamp};

/// The highest `earliest` and `latest` any finished reading returned.
///
/// True time only moves forward, so an earlier reading's `earliest` still
/// bounds it from below, and raising `latest` only widens the interval.
#[derive(Debug)]
pub(crate) struct Monotonic {
    earliest: AtomicI64,
    latest: AtomicI64,
}

impl Monotonic {
    pub(crate) const fn new() -> Self {
        Self { earliest: AtomicI64::new(i64::MIN), latest: AtomicI64::new(i64::MIN) }
    }

    /// Reads the source and clamps the result against earlier readings.
    pub(crate) fn read(
        &self,
        source: impl FnOnce() -> Result<ClockReading, TimeError>,
    ) -> Result<ClockReading, TimeError> {
        // Loaded before the source is read, so they come from readings that true time has passed.
        let floor = Timestamp(self.earliest.load(Ordering::SeqCst).into());
        let ceiling = Timestamp(self.latest.load(Ordering::SeqCst).into());
        let raw = source()?;
        if raw.latest < raw.earliest || raw.latest < floor {
            return Err(TimeError::EmptyInterval);
        }
        let reading =
            ClockReading { earliest: raw.earliest.max(floor), latest: raw.latest.max(ceiling) };
        self.earliest.fetch_max(saturate(reading.earliest), Ordering::SeqCst);
        self.latest.fetch_max(saturate(reading.latest), Ordering::SeqCst);
        Ok(reading)
    }
}

/// Microseconds outside `i64` lie beyond year 290,000, so saturating never tightens a real bound.
fn saturate(timestamp: Timestamp) -> i64 {
    i64::try_from(timestamp.0).unwrap_or(if timestamp.0 < 0 { i64::MIN } else { i64::MAX })
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests fail immediately when a reading is refused")]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn reading(earliest: i128, latest: i128) -> ClockReading {
        ClockReading { earliest: Timestamp(earliest), latest: Timestamp(latest) }
    }

    /// Invariant: a source whose upper bound falls below a proven floor is refused.
    /// Witness: [10, 20] then [0, 5] fails, since true time already passed 10.
    #[test]
    fn contradicting_source_is_refused() {
        let monotonic = Monotonic::new();
        monotonic.read(|| Ok(reading(10, 20))).unwrap();
        let second = monotonic.read(|| Ok(reading(0, 5)));
        assert!(matches!(second, Err(TimeError::EmptyInterval)));
    }

    /// Invariant: an inverted source interval is refused, not repaired by earlier bounds.
    /// Witness: [10, 20] then [15, 12] fails.
    #[test]
    fn inverted_source_is_refused() {
        let monotonic = Monotonic::new();
        monotonic.read(|| Ok(reading(10, 20))).unwrap();
        assert!(matches!(monotonic.read(|| Ok(reading(15, 12))), Err(TimeError::EmptyInterval)));
    }

    proptest! {
        /// Invariant: for any honest source, readings are well formed, contain true time,
        /// and never move backwards.
        /// Witness: true time advances by random steps and each raw interval contains it
        /// with random slack on both sides.
        #[test]
        fn honest_sources_give_monotone_intervals(
            steps in prop::collection::vec((0i128..1_000, 0i128..5_000, 0i128..5_000), 1..64),
        ) {
            let monotonic = Monotonic::new();
            let mut truth = 1_000_000i128;
            let mut previous: Option<ClockReading> = None;
            for (advance, below, above) in steps {
                truth += advance;
                let out = monotonic.read(|| Ok(reading(truth - below, truth + above))).unwrap();
                prop_assert!(out.earliest <= out.latest);
                prop_assert!(out.earliest.0 <= truth && truth <= out.latest.0);
                if let Some(before) = previous {
                    prop_assert!(out.earliest >= before.earliest);
                    prop_assert!(out.latest >= before.latest);
                }
                previous = Some(out);
            }
        }
    }
}
