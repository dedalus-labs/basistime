//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

//! The Python binding of basistime: `basistime.open(config).now()` and `basistime.now()`.

use std::sync::OnceLock;

use ::basistime::{ClockReading, Provider, TimeError as CoreError, TimeProvider};
use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;

create_exception!(basistime, TimeError, PyException, "A provider returned no interval.");
create_exception!(basistime, Unsynchronized, TimeError, "The source does not track UTC.");
create_exception!(
    basistime,
    TooUncertain,
    TimeError,
    "The source proves an interval wider than the limit."
);
create_exception!(
    basistime,
    EmptyInterval,
    TimeError,
    "The source returned an interval that cannot contain true time."
);
create_exception!(basistime, Io, TimeError, "The source could not be reached.");
create_exception!(basistime, Protocol, TimeError, "The source sent a malformed reply.");
create_exception!(
    basistime,
    SharedMemory,
    TimeError,
    "The shared-memory segment could not be read."
);
create_exception!(basistime, ConfigError, TimeError, "The configuration names no provider.");

/// The process's clock, opened from `BASISTIME_PROVIDER` on first use and never replaced.
static PROCESS_CLOCK: OnceLock<Clock> = OnceLock::new();

/// An interval containing true UTC, in nanoseconds since the Unix epoch.
#[pyclass(frozen, module = "basistime")]
struct Interval {
    #[pyo3(get)]
    earliest_ns: i128,
    #[pyo3(get)]
    latest_ns: i128,
    #[pyo3(get)]
    provider: &'static str,
}

#[pymethods]
impl Interval {
    /// Half the interval's width, in nanoseconds.
    #[getter]
    fn half_width_ns(&self) -> i128 {
        (self.latest_ns - self.earliest_ns) / 2
    }

    fn __repr__(&self) -> String {
        format!(
            "Interval(earliest_ns={}, latest_ns={}, provider={:?})",
            self.earliest_ns, self.latest_ns, self.provider
        )
    }
}

/// An open provider.
#[pyclass(frozen, module = "basistime")]
struct Clock(Box<dyn TimeProvider>);

#[pymethods]
impl Clock {
    /// Reads one interval.
    fn now(&self) -> PyResult<Interval> {
        let reading = self.0.now_interval().map_err(|error| raise(&error))?;
        Ok(interval(reading, self.0.name()))
    }
}

fn interval(reading: ClockReading, provider: &'static str) -> Interval {
    Interval {
        earliest_ns: reading.earliest.0 * 1_000,
        latest_ns: reading.latest.0 * 1_000,
        provider,
    }
}

fn raise(error: &CoreError) -> PyErr {
    let message = error.to_string();
    match error.kind() {
        "Unsynchronized" => Unsynchronized::new_err(message),
        "TooUncertain" => TooUncertain::new_err(message),
        "EmptyInterval" => EmptyInterval::new_err(message),
        "Io" => Io::new_err(message),
        "SharedMemory" => SharedMemory::new_err(message),
        _ => Protocol::new_err(message),
    }
}

fn open_provider(provider: Result<Provider, ::basistime::ConfigError>) -> PyResult<Clock> {
    let provider = provider.map_err(|error| ConfigError::new_err(error.to_string()))?;
    let clock = provider.open().map_err(|error| raise(&error))?;
    Ok(Clock(clock))
}

/// Opens the provider a configuration line names, such as `"ntp,max_uncertainty_us=10000"`.
#[pyfunction]
fn open(config: &str) -> PyResult<Clock> {
    open_provider(config.parse())
}

/// Reads one interval from the provider `BASISTIME_PROVIDER` names.
#[pyfunction]
fn now() -> PyResult<Interval> {
    if let Some(clock) = PROCESS_CLOCK.get() {
        return clock.now();
    }
    let opened = open_provider(Provider::from_env())?;
    PROCESS_CLOCK.get_or_init(|| opened).now()
}

#[pymodule]
fn basistime(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = module.py();
    module.add_function(wrap_pyfunction!(open, module)?)?;
    module.add_function(wrap_pyfunction!(now, module)?)?;
    module.add_class::<Interval>()?;
    module.add_class::<Clock>()?;
    module.add("TimeError", py.get_type::<TimeError>())?;
    module.add("Unsynchronized", py.get_type::<Unsynchronized>())?;
    module.add("TooUncertain", py.get_type::<TooUncertain>())?;
    module.add("EmptyInterval", py.get_type::<EmptyInterval>())?;
    module.add("Io", py.get_type::<Io>())?;
    module.add("Protocol", py.get_type::<Protocol>())?;
    module.add("SharedMemory", py.get_type::<SharedMemory>())?;
    module.add("ConfigError", py.get_type::<ConfigError>())?;
    Ok(())
}
