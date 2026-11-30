//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: Apache-2.0
//===----------------------------------------------------------------------===//

//! Needs a Linux kernel clock that a time daemon keeps synchronized.

#![expect(
    clippy::panic,
    clippy::print_stderr,
    reason = "a test fails on a refused source and prints the bound it saw"
)]

use std::time::Duration;

use basistime::KernelNtp;
use basistime_host_tests::{report, sample};

/// Invariant: a synchronized kernel clock yields well-formed intervals that never move backwards.
/// Witness: 2000 readings in a row, each checked against the one before.
#[test]
fn kernel_bounds_this_host() {
    let provider = KernelNtp::new(Duration::from_secs(16))
        .unwrap_or_else(|error| panic!("refused: the kernel clock could not be read: {error}"));
    let widths = sample(&provider);
    eprintln!("{}", report(&provider, &widths));
}
