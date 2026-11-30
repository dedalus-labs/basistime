//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: Apache-2.0
//===----------------------------------------------------------------------===//

//! A bound the caller asserts instead of one a source proves.

use std::time::Duration;

use crate::monotonic::Monotonic;
use crate::time::system_nanos;
use crate::{ClockReading, TimeError, TimeProvider};

/// The local clock, trusted to within a configured offset of true time.
///
/// Returns `now ± max_offset`. Nothing checks the assertion, so use it for
/// tests and local mode only.
#[derive(Debug)]
pub struct Assumed {
    max_offset: Duration,
    monotonic: Monotonic,
}

impl Assumed {
    /// A provider that asserts the local clock is within `max_offset` of true time.
    #[must_use]
    pub const fn new(max_offset: Duration) -> Self {
        Self { max_offset, monotonic: Monotonic::new() }
    }
}

impl TimeProvider for Assumed {
    fn now_interval(&self) -> Result<ClockReading, TimeError> {
        self.monotonic.read(|| Ok(ClockReading::around(system_nanos()?, self.max_offset)))
    }

    fn name(&self) -> &'static str {
        "assumed"
    }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests fail immediately when a reading is refused")]
mod tests {
    use super::*;
    use crate::Timestamp;

    /// Invariant: the interval spans twice the offset, to the microsecond.
    /// Witness: a 100ms offset yields a 200ms width.
    #[test]
    fn width_is_twice_the_offset() {
        let provider = Assumed::new(Duration::from_millis(100));
        let width = provider.now_interval().unwrap().uncertainty();
        assert!(width >= Duration::from_millis(200));
        assert!(width <= Duration::from_micros(200_001));
    }

    /// Invariant: the interval contains wall clock readings taken around it.
    /// Witness: earliest precedes a reading taken first, latest follows one taken after.
    #[test]
    fn interval_contains_now() {
        let provider = Assumed::new(Duration::from_millis(1));
        let before = system_nanos().unwrap() / 1_000;
        let reading = provider.now_interval().unwrap();
        let after = system_nanos().unwrap() / 1_000;
        assert!(reading.earliest <= Timestamp(before));
        assert!(reading.latest >= Timestamp(after));
    }

    /// Invariant: an assumed bound has no daemon to lose.
    /// Witness: `healthy` is true and the name is stable for logs.
    #[test]
    fn always_healthy_with_a_stable_name() {
        let provider = Assumed::new(Duration::from_millis(250));
        assert!(provider.healthy());
        assert_eq!(provider.name(), "assumed");
    }
}
