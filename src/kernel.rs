//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: Apache-2.0
//===----------------------------------------------------------------------===//

//! The maximum error a time daemon writes into the kernel's clock state.

use std::time::Duration;

use rtime_clock::adjtime::{Timex, adjtimex};

use crate::monotonic::Monotonic;
use crate::{ClockReading, TimeError, TimeProvider};

/// The kernel adds 500us to `maxerror` once a second, so up to a second of growth is not yet counted.
const UNCOUNTED_GROWTH: Duration = Duration::from_micros(500);

/// Bounds the system clock with the kernel's `maxerror`.
///
/// Returns `time ± (maxerror + |offset| + 500us)`, where `time`, `maxerror`
/// and the pending `offset` come from one `adjtimex` call. Refuses readings
/// while the kernel marks the clock unsynchronized or in error.
///
/// The bound is only as sound as the daemon that writes `maxerror`: chronyd
/// and ntpd write their root distance, while a daemon that writes zero makes
/// the bound meaningless.
#[derive(Debug)]
pub struct KernelNtp {
    max_uncertainty: Duration,
    monotonic: Monotonic,
}

impl KernelNtp {
    /// A provider over this host's kernel clock, failing if the kernel refuses the query.
    pub fn new(max_uncertainty: Duration) -> Result<Self, TimeError> {
        read_kernel()?;
        Ok(Self { max_uncertainty, monotonic: Monotonic::new() })
    }
}

impl TimeProvider for KernelNtp {
    fn now_interval(&self) -> Result<ClockReading, TimeError> {
        self.monotonic.read(|| interval(&read_kernel()?))?.within(self.max_uncertainty)
    }

    fn name(&self) -> &'static str {
        "kernel-ntp"
    }
}

/// The fields of one `adjtimex` answer that the bound reads.
#[derive(Debug, Clone, Copy)]
struct KernelClock {
    state: i32,
    status: i32,
    max_error_micros: i64,
    offset: i64,
    seconds: i64,
    fraction: i64,
}

fn read_kernel() -> Result<KernelClock, TimeError> {
    // A zeroed request sets no modes, so the call only reads.
    let mut request = Timex::new();
    let state = adjtimex(&mut request)?;
    let answer = &request.0;
    Ok(KernelClock {
        state,
        status: answer.status,
        max_error_micros: answer.maxerror,
        offset: answer.offset,
        seconds: answer.time.tv_sec,
        fraction: answer.time.tv_usec,
    })
}

fn interval(clock: &KernelClock) -> Result<ClockReading, TimeError> {
    if clock.status & libc::STA_UNSYNC != 0 {
        return Err(TimeError::Unsynchronized("the kernel marks the clock unsynchronized"));
    }
    if clock.state == libc::TIME_ERROR {
        return Err(TimeError::Unsynchronized("the kernel reports a clock error"));
    }
    // With STA_NANO the kernel reports the time fraction and offset in nanoseconds.
    let unit = if clock.status & libc::STA_NANO != 0 { 1 } else { 1_000 };
    let max_error = u64::try_from(clock.max_error_micros)
        .map_err(|_| TimeError::Protocol("the kernel reported a negative maxerror"))?;
    let offset = Duration::from_nanos(clock.offset.unsigned_abs() * unit);
    let now =
        i128::from(clock.seconds) * 1_000_000_000 + i128::from(clock.fraction) * i128::from(unit);
    let half_width = Duration::from_micros(max_error) + offset + UNCOUNTED_GROWTH;
    Ok(ClockReading::around(now, half_width))
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests fail immediately when a reading is refused")]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::Timestamp;

    fn synced(max_error_micros: i64, offset: i64, nano: bool) -> KernelClock {
        let status = if nano { libc::STA_PLL | libc::STA_NANO } else { libc::STA_PLL };
        KernelClock {
            state: libc::TIME_OK,
            status,
            max_error_micros,
            offset,
            seconds: 100,
            fraction: 0,
        }
    }

    /// Invariant: an unsynchronized or failed kernel clock proves nothing.
    /// Witness: `STA_UNSYNC` and the `TIME_ERROR` state each refuse.
    #[test]
    fn unsynchronized_or_failed_clock_refuses() {
        let unsynced = KernelClock { status: libc::STA_UNSYNC, ..synced(100, 0, false) };
        let failed = KernelClock { state: libc::TIME_ERROR, ..synced(100, 0, false) };
        for refused in [unsynced, failed] {
            assert!(matches!(interval(&refused), Err(TimeError::Unsynchronized(_))));
        }
    }

    /// Invariant: a negative maxerror would shrink the bound, so it is refused.
    /// Witness: maxerror -1 fails.
    #[test]
    fn negative_max_error_refuses() {
        assert!(matches!(interval(&synced(-1, 0, false)), Err(TimeError::Protocol(_))));
    }

    /// Invariant: the bound is maxerror plus the pending offset plus one second of growth.
    /// Witness: maxerror 1000us and offset -250us in microsecond mode give ±1750us at 100s.
    #[test]
    fn bound_sums_its_terms_in_microseconds() {
        let reading = interval(&synced(1_000, -250, false)).unwrap();
        assert_eq!(reading.earliest, Timestamp(100_000_000 - 1_750));
        assert_eq!(reading.latest, Timestamp(100_000_000 + 1_750));
    }

    /// Invariant: with `STA_NANO` the offset and time fraction are nanoseconds.
    /// Witness: offset 250000ns and fraction 3000ns put the centre at 100.000003s, ±1750us.
    #[test]
    fn nano_mode_reads_nanoseconds() {
        let clock = KernelClock { fraction: 3_000, ..synced(1_000, 250_000, true) };
        let reading = interval(&clock).unwrap();
        assert_eq!(reading.earliest, Timestamp(100_000_003 - 1_750));
        assert_eq!(reading.latest, Timestamp(100_000_003 + 1_750));
    }

    proptest! {
        /// Invariant: when the clock is within maxerror plus the pending offset, the interval contains true time.
        /// Witness: random maxerror, offset and error share on both clock units.
        #[test]
        fn honest_kernel_contains_true_time(
            max_error in 0i64..16_000_000,
            offset in -500_000i64..500_000,
            share in -1.0f64..1.0,
            nano in any::<bool>(),
        ) {
            let unit = if nano { 1 } else { 1_000 };
            #[expect(clippy::cast_precision_loss, clippy::cast_possible_truncation, reason = "errors stay below 17s")]
            let error = (share * (max_error * 1_000 + offset.abs() * unit) as f64) as i128;
            let clock = synced(max_error, offset, nano);
            let truth = 100_000_000_000i128 - error;
            let reading = interval(&clock).unwrap();
            prop_assert!(reading.earliest.0 * 1_000 <= truth);
            prop_assert!(reading.latest.0 * 1_000 >= truth);
        }
    }
}
