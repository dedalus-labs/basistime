//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

//! Needs a bounded-time daemon writing the `ClockBound` 2.x segment at /var/run/clockbound/shm0.

#![expect(
    clippy::panic,
    clippy::print_stderr,
    reason = "a test fails on a refused source and prints the bound it saw"
)]

use std::time::Duration;

use basistime::SharedMemory;
use basistime_host_tests::{report, sample};

/// Invariant: the segment yields well-formed intervals that never move backwards, read from
/// several threads at once.
/// Witness: four threads take 2000 readings each, each checked against the one before.
#[test]
fn shared_memory_bounds_this_host() {
    let provider = SharedMemory::open(Duration::from_secs(1))
        .unwrap_or_else(|error| panic!("refused: no shared-memory segment: {error}"));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| sample(&provider));
        }
    });
    let widths = sample(&provider);
    eprintln!("{}", report(&provider, &widths));
}
