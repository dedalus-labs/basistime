//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: Apache-2.0
//===----------------------------------------------------------------------===//

//! Needs a synchronized chronyd answering on 127.0.0.1:323.

#![expect(
    clippy::panic,
    clippy::print_stderr,
    reason = "a test fails on a refused source and prints the bound it saw"
)]

use std::time::Duration;

use basistime::Chrony;
use basistime_host_tests::{report, sample};

/// Invariant: a synchronized chronyd yields well-formed intervals that never move backwards.
/// Witness: 2000 readings in a row, each checked against the one before.
#[test]
fn chrony_bounds_this_host() {
    let provider = Chrony::local(Duration::from_secs(1)).unwrap_or_else(|error| {
        panic!("refused: chronyd did not answer on 127.0.0.1:323: {error}")
    });
    let widths = sample(&provider);
    eprintln!("{}", report(&provider, &widths));
}
