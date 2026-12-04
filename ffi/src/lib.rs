//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

//! The C ABI of basistime.
//!
//! A caller opens a clock from a configuration line, reads intervals from it,
//! and frees it. Every call returns a [`BasistimeStatus`]; after a failure,
//! [`basistime_last_error`] describes it. This crate holds all of the
//! project's unsafe code: each block dereferences a pointer the caller passed,
//! under the contract its function documents.

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char};

use basistime::{ClockReading, Provider, TimeError, TimeProvider};

/// The outcome of a call. The names match `basistime::TimeError`'s variants.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BasistimeStatus {
    /// The call succeeded.
    Ok = 0,
    /// The source does not track UTC.
    Unsynchronized = 1,
    /// The source proves an interval wider than the configured limit.
    TooUncertain = 2,
    /// The source returned an interval that cannot contain true time.
    EmptyInterval = 3,
    /// The source could not be reached.
    Io = 4,
    /// The source sent a malformed reply.
    Protocol = 5,
    /// The shared-memory segment could not be read.
    SharedMemory = 6,
    /// The configuration line names no provider.
    Config = 7,
    /// A required pointer was null, or a string was not UTF-8.
    InvalidArgument = 8,
    /// A bound lies outside the nanoseconds an `int64_t` holds.
    OutOfRange = 9,
}

/// An interval containing true UTC, in nanoseconds since the Unix epoch.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BasistimeInterval {
    /// Earliest possible true time.
    pub earliest_ns: i64,
    /// Latest possible true time.
    pub latest_ns: i64,
}

/// An open clock. Opaque to C.
pub struct BasistimeClock(Box<dyn TimeProvider>);

thread_local! {
    // C callers read the message after the failing call on the same thread.
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::default());
}

fn fail(status: BasistimeStatus, message: &str) -> BasistimeStatus {
    let message = CString::new(message.replace('\0', " ")).unwrap_or_default();
    LAST_ERROR.with_borrow_mut(|last| *last = message);
    status
}

fn fail_time(error: &TimeError) -> BasistimeStatus {
    let status = match error.kind() {
        "Unsynchronized" => BasistimeStatus::Unsynchronized,
        "TooUncertain" => BasistimeStatus::TooUncertain,
        "EmptyInterval" => BasistimeStatus::EmptyInterval,
        "Io" => BasistimeStatus::Io,
        "SharedMemory" => BasistimeStatus::SharedMemory,
        _ => BasistimeStatus::Protocol,
    };
    fail(status, &error.to_string())
}

fn interval(reading: ClockReading) -> Option<BasistimeInterval> {
    let nanos = |micros: i128| i64::try_from(micros.checked_mul(1_000)?).ok();
    Some(BasistimeInterval {
        earliest_ns: nanos(reading.earliest.0)?,
        latest_ns: nanos(reading.latest.0)?,
    })
}

/// Opens the clock that `config` names, such as `"ntp,max_uncertainty_us=10000"`.
///
/// On success, writes a clock to `*out` that the caller frees with [`basistime_free`].
///
/// # Safety
///
/// `config` is null or a NUL-terminated string, and `out` is null or valid for one write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn basistime_open(
    config: *const c_char,
    out: *mut *mut BasistimeClock,
) -> BasistimeStatus {
    if config.is_null() || out.is_null() {
        return fail(BasistimeStatus::InvalidArgument, "config and out must not be null");
    }
    // SAFETY: the caller passes a NUL-terminated string, checked non-null above.
    let config = unsafe { CStr::from_ptr(config) };
    let Ok(config) = config.to_str() else {
        return fail(BasistimeStatus::InvalidArgument, "config is not UTF-8");
    };
    let provider: Provider = match config.parse() {
        Ok(provider) => provider,
        Err(error) => return fail(BasistimeStatus::Config, &error.to_string()),
    };
    match provider.open() {
        Ok(clock) => {
            let clock = Box::into_raw(Box::new(BasistimeClock(clock)));
            // SAFETY: the caller passes `out` valid for one write, checked non-null above.
            unsafe { out.write(clock) };
            BasistimeStatus::Ok
        }
        Err(error) => fail_time(&error),
    }
}

/// Reads one interval from `clock` into `*out`.
///
/// # Safety
///
/// `clock` is null or a clock from [`basistime_open`] not yet freed, and `out` is null or valid
/// for one write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn basistime_now(
    clock: *const BasistimeClock,
    out: *mut BasistimeInterval,
) -> BasistimeStatus {
    if clock.is_null() || out.is_null() {
        return fail(BasistimeStatus::InvalidArgument, "clock and out must not be null");
    }
    // SAFETY: the caller passes a live clock from `basistime_open`, checked non-null above.
    let clock = unsafe { &*clock };
    let reading = match clock.0.now_interval() {
        Ok(reading) => reading,
        Err(error) => return fail_time(&error),
    };
    let Some(interval) = interval(reading) else {
        return fail(BasistimeStatus::OutOfRange, "the interval does not fit int64_t nanoseconds");
    };
    // SAFETY: the caller passes `out` valid for one write, checked non-null above.
    unsafe { out.write(interval) };
    BasistimeStatus::Ok
}

/// The message of this thread's last failed call, valid until its next call.
#[unsafe(no_mangle)]
pub extern "C" fn basistime_last_error() -> *const c_char {
    // The buffer lives in this thread's slot until the next failure replaces it.
    LAST_ERROR.with_borrow(|last| last.as_ptr())
}

/// Frees a clock from [`basistime_open`]. A null clock is ignored.
///
/// # Safety
///
/// `clock` is null or a clock from [`basistime_open`] not yet freed, and no other call uses it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn basistime_free(clock: *mut BasistimeClock) {
    if clock.is_null() {
        return;
    }
    // SAFETY: the caller passes a clock `basistime_open` boxed, freed exactly once.
    drop(unsafe { Box::from_raw(clock) });
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests fail immediately when a call is refused")]
mod tests {
    use std::ptr;

    use super::*;

    fn last_error() -> String {
        // SAFETY: `basistime_last_error` returns this thread's live NUL-terminated buffer.
        unsafe { CStr::from_ptr(basistime_last_error()) }.to_str().unwrap().to_owned()
    }

    /// Invariant: an assumed clock opens, reads a well-formed interval of twice its offset,
    /// and frees.
    /// Witness: a 5ms offset yields a width of 10ms to the microsecond.
    #[test]
    fn assumed_clock_round_trips() {
        let mut clock = ptr::null_mut();
        // SAFETY: the configuration is a NUL-terminated literal and `clock` is a local.
        let opened =
            unsafe { basistime_open(c"assumed,max_offset_us=5000".as_ptr(), &raw mut clock) };
        assert_eq!(opened, BasistimeStatus::Ok);
        let mut out = BasistimeInterval::default();
        // SAFETY: `clock` came from `basistime_open` and `out` is a local.
        assert_eq!(unsafe { basistime_now(clock, &raw mut out) }, BasistimeStatus::Ok);
        let width = out.latest_ns - out.earliest_ns;
        assert!((10_000_000..=10_001_000).contains(&width), "{out:?}");
        // SAFETY: `clock` came from `basistime_open` and is freed once.
        unsafe { basistime_free(clock) };
    }

    /// Invariant: a bad configuration and null pointers fail with their status and a message.
    /// Witness: an unknown provider is `Config`, a null config is `InvalidArgument`.
    #[test]
    fn failures_carry_a_status_and_message() {
        let mut clock = ptr::null_mut();
        // SAFETY: the configuration is a NUL-terminated literal and `clock` is a local.
        let refused = unsafe { basistime_open(c"sundial".as_ptr(), &raw mut clock) };
        assert_eq!(refused, BasistimeStatus::Config);
        assert!(last_error().contains("sundial"));
        // SAFETY: null pointers are refused before any dereference.
        let null = unsafe { basistime_open(ptr::null(), &raw mut clock) };
        assert_eq!(null, BasistimeStatus::InvalidArgument);
        // SAFETY: null pointers are refused before any dereference.
        let null_now = unsafe { basistime_now(ptr::null(), ptr::null_mut()) };
        assert_eq!(null_now, BasistimeStatus::InvalidArgument);
        // SAFETY: a null clock is ignored.
        unsafe { basistime_free(ptr::null_mut()) };
    }
}
