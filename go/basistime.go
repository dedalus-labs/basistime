//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

// Package basistime reads clocks with error bounds through the basistime C
// library. Link it by pointing CGO_LDFLAGS at the directory that holds
// libbasistime.a, from the release archive for your target.
package basistime

/*
#cgo LDFLAGS: -lbasistime -lm
#cgo linux LDFLAGS: -ldl -lpthread
#include <stdlib.h>
#include "basistime.h"
*/
import "C"

import (
	"errors"
	"fmt"
	"os"
	"runtime"
	"sync"
	"time"
	"unsafe"
)

// Interval contains true UTC.
type Interval struct {
	Earliest time.Time
	Latest   time.Time
}

// HalfWidth is half the interval's width.
func (i Interval) HalfWidth() time.Duration {
	return i.Latest.Sub(i.Earliest) / 2
}

// Kind names why a provider returned no interval, as basistime::TimeError's variants do.
type Kind string

// The kinds of failure.
const (
	Unsynchronized  Kind = "Unsynchronized"
	TooUncertain    Kind = "TooUncertain"
	EmptyInterval   Kind = "EmptyInterval"
	Io              Kind = "Io"
	Protocol        Kind = "Protocol"
	SharedMemory    Kind = "SharedMemory"
	ConfigError     Kind = "ConfigError"
	InvalidArgument Kind = "InvalidArgument"
	OutOfRange      Kind = "OutOfRange"
)

var kinds = map[C.enum_BasistimeStatus]Kind{
	C.BASISTIME_STATUS_UNSYNCHRONIZED:   Unsynchronized,
	C.BASISTIME_STATUS_TOO_UNCERTAIN:    TooUncertain,
	C.BASISTIME_STATUS_EMPTY_INTERVAL:   EmptyInterval,
	C.BASISTIME_STATUS_IO:               Io,
	C.BASISTIME_STATUS_PROTOCOL:         Protocol,
	C.BASISTIME_STATUS_SHARED_MEMORY:    SharedMemory,
	C.BASISTIME_STATUS_CONFIG:           ConfigError,
	C.BASISTIME_STATUS_INVALID_ARGUMENT: InvalidArgument,
	C.BASISTIME_STATUS_OUT_OF_RANGE:     OutOfRange,
}

// Error is a failed call. Compare its Kind, or use errors.Is with a Kind.
type Error struct {
	Kind    Kind
	Message string
}

func (e *Error) Error() string { return fmt.Sprintf("basistime: %s: %s", e.Kind, e.Message) }

// Is reports whether target is this error's Kind.
func (e *Error) Is(target error) bool {
	var other *Error
	return errors.As(target, &other) && other.Kind == e.Kind
}

// lastError reads the message on the thread that made the failing call.
func lastError(status C.enum_BasistimeStatus) error {
	return &Error{Kind: kinds[status], Message: C.GoString(C.basistime_last_error())}
}

// Clock is an open provider.
type Clock struct {
	clock *C.BasistimeClock
}

// Open opens the provider a configuration line names, such as "ntp,max_uncertainty_us=10000".
func Open(config string) (*Clock, error) {
	text := C.CString(config)
	defer C.free(unsafe.Pointer(text))
	runtime.LockOSThread()
	defer runtime.UnlockOSThread()
	var clock *C.BasistimeClock
	if status := C.basistime_open(text, &clock); status != C.BASISTIME_STATUS_OK {
		return nil, lastError(status)
	}
	c := &Clock{clock: clock}
	runtime.SetFinalizer(c, func(c *Clock) { C.basistime_free(c.clock) })
	return c, nil
}

// Now reads one interval.
func (c *Clock) Now() (Interval, error) {
	runtime.LockOSThread()
	defer runtime.UnlockOSThread()
	var out C.BasistimeInterval
	status := C.basistime_now(c.clock, &out)
	runtime.KeepAlive(c)
	if status != C.BASISTIME_STATUS_OK {
		return Interval{}, lastError(status)
	}
	return Interval{
		Earliest: time.Unix(0, int64(out.earliest_ns)),
		Latest:   time.Unix(0, int64(out.latest_ns)),
	}, nil
}

var process = sync.OnceValues(func() (*Clock, error) {
	config, ok := os.LookupEnv("BASISTIME_PROVIDER")
	if !ok {
		return nil, &Error{Kind: ConfigError, Message: "BASISTIME_PROVIDER is not set"}
	}
	return Open(config)
})

// Now reads one interval from the provider BASISTIME_PROVIDER names, opened once per process.
func Now() (Interval, error) {
	clock, err := process()
	if err != nil {
		return Interval{}, err
	}
	return clock.Now()
}
