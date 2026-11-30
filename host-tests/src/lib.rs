//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: Apache-2.0
//===----------------------------------------------------------------------===//

//! Shared checks for tests that read a real source.
//!
//! Each test names the source it needs and fails when that source is absent,
//! so a host without it reports a refusal instead of a pass.

#![expect(clippy::panic, reason = "a test reports a refused source by failing")]

use std::time::Duration;

use basistime::{ClockReading, TimeProvider};

/// Readings each test takes.
pub const READINGS: usize = 2_000;

/// Takes [`READINGS`] readings and checks each is well formed and none moves backwards.
///
/// Returns the widths seen, sorted, for the test to report.
pub fn sample(provider: &dyn TimeProvider) -> Vec<Duration> {
    let mut widths = Vec::with_capacity(READINGS);
    let mut previous: Option<ClockReading> = None;
    for _ in 0..READINGS {
        let reading = provider
            .now_interval()
            .unwrap_or_else(|error| panic!("{} refused a reading: {error}", provider.name()));
        assert!(reading.earliest <= reading.latest, "{reading:?} is inverted");
        if let Some(before) = previous {
            assert!(reading.earliest >= before.earliest, "{reading:?} moved back from {before:?}");
            assert!(reading.latest >= before.latest, "{reading:?} moved back from {before:?}");
        }
        widths.push(reading.uncertainty());
        previous = Some(reading);
    }
    widths.sort_unstable();
    widths
}

/// One line with the provider and the minimum, median and maximum half-width.
pub fn report(provider: &dyn TimeProvider, widths: &[Duration]) -> String {
    format!(
        "{}: half-width min {:?}, median {:?}, max {:?} over {} readings",
        provider.name(),
        widths[0] / 2,
        widths[widths.len() / 2] / 2,
        widths[widths.len() - 1] / 2,
        widths.len()
    )
}
