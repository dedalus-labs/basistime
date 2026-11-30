//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

package basistime

import (
	"errors"
	"testing"
	"time"
)

const assumed = "assumed,max_offset_us=5000"

// The Assumed provider runs on every CI runner, so these exercise the whole cgo path.
func TestAssumedIntervalSpansTwiceTheOffset(t *testing.T) {
	clock, err := Open(assumed)
	if err != nil {
		t.Fatal(err)
	}
	interval, err := clock.Now()
	if err != nil {
		t.Fatal(err)
	}
	if half := interval.HalfWidth(); half < 5*time.Millisecond || half > 5001*time.Microsecond {
		t.Fatalf("half-width %v, want 5ms", half)
	}
}

func TestBadConfigurationIsConfigError(t *testing.T) {
	_, err := Open("sundial")
	if !errors.Is(err, &Error{Kind: ConfigError}) {
		t.Fatalf("got %v, want a ConfigError", err)
	}
}

func BenchmarkNow(b *testing.B) {
	clock, err := Open(assumed)
	if err != nil {
		b.Fatal(err)
	}
	for b.Loop() {
		if _, err := clock.Now(); err != nil {
			b.Fatal(err)
		}
	}
}
