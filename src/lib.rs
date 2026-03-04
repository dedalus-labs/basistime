//! Bounded-time provider with a TrueTime-style API.
//!
//! Returns time as an interval `[earliest, latest]` with bounded uncertainty.
//! Enables commit-wait and safe time-based validation.
//!
//! # Backends
//!
//! - `AssumedBound`: Fixed max offset (e.g., 250-500ms). Portable for dev/test.
//! - `ClockBound` (feature: `clockbound`): Integrates with the open-source
//!   ClockBound daemon (NTP/PTP/VMClock). Best accuracy on PHC/Time Sync
//!   setups (e.g., Nitro + PHC), but works anywhere the daemon runs and has
//!   a disciplined time source.
//!
//! # Guidance
//!
//! - Always enforce a maximum acceptable uncertainty and fail-stop when exceeded.
//! - Commit-wait until `earliest > commit_ts` to ensure external consistency.
//! - ClockBound provides a TrueTime-shaped interval; it does not make skew zero.
//!   Correctness comes from your enforcement of the bound.
//!
//! # Example
//!
//! ```
//! use realoj::{AssumedBound, TimeProvider};
//! use std::time::Duration;
//!
//! let provider = AssumedBound::new(Duration::from_millis(250));
//! let reading = provider.now_interval().unwrap();
//!
//! println!("[{:?}, {:?}]", reading.earliest, reading.latest);
//! ```

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use thiserror::Error;

/// Timestamp in microseconds since Unix epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp(pub i128);

impl Timestamp {
    #[allow(clippy::expect_used)] // System time before Unix epoch = hardware failure
    fn now_micros() -> Self {
        let micros = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time before Unix epoch")
            .as_micros();
        Self(micros as i128)
    }
}

/// Bounded time reading: `[earliest, latest]` containing true time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockReading {
    /// Earliest possible true time.
    pub earliest: Timestamp,
    /// Latest possible true time.
    pub latest: Timestamp,
}

impl ClockReading {
    /// Width of the uncertainty interval.
    #[must_use]
    pub fn uncertainty(&self) -> Duration {
        let delta = (self.latest.0 - self.earliest.0).max(0) as u128;
        Duration::from_micros(delta as u64)
    }
}

/// Time source errors.
#[derive(Debug, Error)]
pub enum TimeError {
    /// Source unhealthy or unavailable.
    #[error("time source unhealthy: {0}")]
    Unhealthy(&'static str),

    /// Invalid interval (earliest > latest).
    #[error("empty interval")]
    EmptyInterval,

    /// ClockBound daemon error.
    #[cfg(feature = "clockbound")]
    #[error("clockbound: {0:?}")]
    ClockBound(clock_bound::client::ClockBoundError),
}

/// Bounded-time provider trait.
pub trait TimeProvider: Send + Sync {
    /// Returns `[earliest, latest]` interval containing true time.
    fn now_interval(&self) -> Result<ClockReading, TimeError>;

    /// Whether the provider is healthy.
    fn healthy(&self) -> bool;

    /// Provider name for logging.
    fn name(&self) -> &'static str;

    /// Current uncertainty, if available.
    fn uncertainty(&self) -> Option<Duration> {
        self.now_interval().ok().map(|r| r.uncertainty())
    }
}

// --- Assumed Bound ---

/// Assumed clock error bound with fixed max offset.
///
/// Returns `[now - offset, now + offset]`. Use when ClockBound isn't available.
/// You're *assuming* your clock could be off by at most `max_offset`.
#[derive(Debug, Clone)]
pub struct AssumedBound {
    max_offset: Duration,
}

impl AssumedBound {
    /// Create provider with assumed max offset (e.g., 250ms).
    #[must_use]
    pub const fn new(max_offset: Duration) -> Self {
        Self { max_offset }
    }
}

impl TimeProvider for AssumedBound {
    fn now_interval(&self) -> Result<ClockReading, TimeError> {
        let now = Timestamp::now_micros();
        let offset = self.max_offset.as_micros() as i128;
        Ok(ClockReading {
            earliest: Timestamp(now.0 - offset),
            latest: Timestamp(now.0 + offset),
        })
    }

    fn healthy(&self) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        "assumed-bound"
    }
}

// --- ClockBound ---

/// ClockBound daemon backend (feature-gated).
///
/// Integrates with the open-source ClockBound daemon (NTP/PTP/VMClock).
/// Best accuracy on hosts with PHC/Time Sync; works anywhere the daemon runs
/// and has a disciplined time source.
#[cfg(feature = "clockbound")]
pub mod clockbound {
    use super::{ClockReading, TimeError, TimeProvider, Timestamp};
    use std::time::Duration;

    use clock_bound::client::{
        CLOCKBOUND_SHM_CLIENT_DEFAULT_PATH, ClockBoundClient, ClockStatus, VMCLOCK_SHM_DEFAULT_PATH,
    };

    /// ClockBound-backed provider.
    ///
    /// Requires the ClockBound daemon running locally.
    pub struct ClockBound {
        client: std::sync::Mutex<ClockBoundClient>,
        max_uncertainty: Duration,
        /// If true, treat `FreeRunning` status as unhealthy.
        strict_sync: bool,
    }

    // Safety: ClockBoundClient uses shared memory pointers that are not marked Send/Sync.
    // We only access the client under a `Mutex`, and the underlying memory is read-only from
    // our perspective (we consume timestamp snapshots). This allows ClockBound to be used as
    // a `dyn TimeProvider` (which requires Send+Sync) in multi-threaded runtimes.
    unsafe impl Send for ClockBound {}
    unsafe impl Sync for ClockBound {}

    impl ClockBound {
        /// Create provider with max acceptable uncertainty.
        ///
        /// Returns `TimeError::Unhealthy` if uncertainty exceeds threshold
        /// or if the clock is not `Synchronized`.
        pub fn new(client: ClockBoundClient, max_uncertainty: Duration) -> Self {
            Self {
                client: std::sync::Mutex::new(client),
                max_uncertainty,
                strict_sync: true,
            }
        }

        /// Create provider that tolerates `FreeRunning` status.
        ///
        /// Use when brief sync loss is acceptable (e.g., NTP flapping).
        /// Still rejects `Unknown` and `Disrupted`.
        pub fn new_lenient(client: ClockBoundClient, max_uncertainty: Duration) -> Self {
            Self {
                client: std::sync::Mutex::new(client),
                max_uncertainty,
                strict_sync: false,
            }
        }

        /// Build provider using ClockBound default shared-memory paths.
        pub fn from_default_paths(
            max_uncertainty: Duration,
            strict_sync: bool,
        ) -> Result<Self, TimeError> {
            let client = ClockBoundClient::new_with_paths(
                CLOCKBOUND_SHM_CLIENT_DEFAULT_PATH,
                VMCLOCK_SHM_DEFAULT_PATH,
            )
            .map_err(TimeError::ClockBound)?;
            Ok(if strict_sync {
                Self::new(client, max_uncertainty)
            } else {
                Self::new_lenient(client, max_uncertainty)
            })
        }
    }

    /// Convert sec/nsec pair to microseconds.
    fn sec_nsec_to_micros(sec: i64, nsec: i64) -> i128 {
        sec as i128 * 1_000_000 + nsec as i128 / 1_000
    }

    impl TimeProvider for ClockBound {
        #[allow(clippy::expect_used)] // Poisoned mutex = prior panic
        fn now_interval(&self) -> Result<ClockReading, TimeError> {
            let mut client = self.client.lock().expect("lock poisoned");
            let result = client.now().map_err(TimeError::ClockBound)?;

            // Check clock status before using the interval
            match result.clock_status {
                ClockStatus::Synchronized => {}                     // Good
                ClockStatus::FreeRunning if !self.strict_sync => {} // Tolerate if lenient
                ClockStatus::FreeRunning => {
                    return Err(TimeError::Unhealthy("clock free-running (not synced)"));
                }
                ClockStatus::Disrupted => {
                    return Err(TimeError::Unhealthy("clock disrupted"));
                }
                ClockStatus::Unknown => {
                    return Err(TimeError::Unhealthy("clock status unknown"));
                }
            }

            let reading = ClockReading {
                earliest: Timestamp(sec_nsec_to_micros(
                    result.earliest.tv_sec(),
                    result.earliest.tv_nsec(),
                )),
                latest: Timestamp(sec_nsec_to_micros(
                    result.latest.tv_sec(),
                    result.latest.tv_nsec(),
                )),
            };

            if reading.latest.0 < reading.earliest.0 {
                return Err(TimeError::EmptyInterval);
            }

            if reading.uncertainty() > self.max_uncertainty {
                return Err(TimeError::Unhealthy("uncertainty exceeded"));
            }

            Ok(reading)
        }

        fn healthy(&self) -> bool {
            self.now_interval().is_ok()
        }

        fn name(&self) -> &'static str {
            "clockbound"
        }
    }
}

// --- Commit-Wait ---

/// Block until `earliest > commit_ts`.
///
/// Spin-sleeps until the commit timestamp is certainly in the past.
/// For async, wrap in `spawn_blocking`.
pub fn commit_wait<P: TimeProvider + ?Sized>(
    provider: &P,
    commit_ts: Timestamp,
) -> Result<(), TimeError> {
    loop {
        let reading = provider.now_interval()?;
        if reading.earliest.0 > commit_ts.0 {
            return Ok(());
        }
        std::thread::sleep(Duration::from_micros(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- AssumedBound invariants ---

    #[test]
    fn assumed_symmetric_interval() {
        let provider = AssumedBound::new(Duration::from_millis(100));
        let reading = provider.now_interval().unwrap();

        let uncertainty = reading.uncertainty();
        assert!(uncertainty >= Duration::from_millis(199));
        assert!(uncertainty <= Duration::from_millis(201));
    }

    #[test]
    fn assumed_always_healthy() {
        let provider = AssumedBound::new(Duration::from_millis(250));
        assert!(provider.healthy());
    }

    #[test]
    fn assumed_name() {
        let provider = AssumedBound::new(Duration::from_millis(250));
        assert_eq!(provider.name(), "assumed-bound");
    }

    #[test]
    fn assumed_zero_offset() {
        // Zero offset = point-in-time (no uncertainty)
        let provider = AssumedBound::new(Duration::ZERO);
        let reading = provider.now_interval().unwrap();
        assert_eq!(reading.uncertainty(), Duration::ZERO);
        assert_eq!(reading.earliest, reading.latest);
    }

    #[test]
    fn assumed_large_offset() {
        // Large offset = wide interval
        let provider = AssumedBound::new(Duration::from_secs(10));
        let reading = provider.now_interval().unwrap();
        assert!(reading.uncertainty() >= Duration::from_secs(19));
        assert!(reading.uncertainty() <= Duration::from_secs(21));
    }

    #[test]
    fn assumed_interval_contains_now() {
        // The interval should contain the current time
        let provider = AssumedBound::new(Duration::from_millis(100));
        let before = Timestamp::now_micros();
        let reading = provider.now_interval().unwrap();
        let after = Timestamp::now_micros();

        // now should be within [earliest, latest]
        assert!(reading.earliest.0 <= before.0);
        assert!(reading.latest.0 >= after.0);
    }

    #[test]
    fn assumed_monotonic_earliest() {
        // Multiple calls should have non-decreasing earliest
        let provider = AssumedBound::new(Duration::from_millis(100));
        let r1 = provider.now_interval().unwrap();
        std::thread::sleep(Duration::from_millis(10));
        let r2 = provider.now_interval().unwrap();
        assert!(r2.earliest.0 >= r1.earliest.0);
    }

    // --- Timestamp invariants ---

    #[test]
    fn timestamp_ordering() {
        let t1 = Timestamp(100);
        let t2 = Timestamp(200);
        assert!(t1 < t2);
        assert!(t2 > t1);
    }

    #[test]
    fn timestamp_equality() {
        let t1 = Timestamp(100);
        let t2 = Timestamp(100);
        assert_eq!(t1, t2);
    }

    #[test]
    fn timestamp_clone() {
        let t1 = Timestamp(12345);
        let t2 = t1;
        assert_eq!(t1, t2);
    }

    #[test]
    fn timestamp_now_reasonable() {
        // Should be after Jan 1, 2020 (in microseconds)
        let jan_2020_micros: i128 = 1_577_836_800_000_000;
        let now = Timestamp::now_micros();
        assert!(now.0 > jan_2020_micros);
    }

    // --- ClockReading invariants ---

    #[test]
    fn uncertainty_clamps_to_zero() {
        let reading = ClockReading {
            earliest: Timestamp(200),
            latest: Timestamp(100),
        };
        assert_eq!(reading.uncertainty(), Duration::ZERO);
    }

    #[test]
    fn uncertainty_correct() {
        let reading = ClockReading {
            earliest: Timestamp(1_000_000), // 1 second
            latest: Timestamp(1_100_000),   // 1.1 seconds
        };
        assert_eq!(reading.uncertainty(), Duration::from_micros(100_000));
    }

    #[test]
    fn reading_clone() {
        let r1 = ClockReading {
            earliest: Timestamp(100),
            latest: Timestamp(200),
        };
        let r2 = r1;
        assert_eq!(r1, r2);
    }

    // --- commit_wait invariants ---

    #[test]
    fn commit_wait_returns_immediately_for_past() {
        let provider = AssumedBound::new(Duration::from_millis(100));
        // Commit timestamp far in the past
        let past = Timestamp(0);
        let result = commit_wait(&provider, past);
        assert!(result.is_ok());
    }

    #[test]
    fn commit_wait_blocks_until_past() {
        // Use a non-trivial offset so commit_wait must sleep (not just re-check).
        // With offset=10ms, waiting for `latest` requires roughly ~20ms.
        let provider = AssumedBound::new(Duration::from_millis(10));
        let reading = provider.now_interval().unwrap();
        // Commit at current latest - should wait until the uncertainty window passes.
        let start = std::time::Instant::now();
        let result = commit_wait(&provider, reading.latest);
        let elapsed = start.elapsed();
        assert!(result.is_ok());
        // Should have waited at least a few milliseconds.
        assert!(elapsed >= Duration::from_millis(5));
    }

    // --- TimeProvider trait invariants ---

    #[test]
    fn trait_uncertainty_uses_interval() {
        let provider = AssumedBound::new(Duration::from_millis(50));
        let direct = provider.now_interval().unwrap().uncertainty();
        let via_trait = provider.uncertainty().unwrap();
        // Should be very close (time passes between calls)
        let diff = direct.abs_diff(via_trait);
        assert!(diff < Duration::from_millis(10));
    }

    #[cfg(feature = "clockbound")]
    #[test]
    fn clockbound_from_default_paths_fails_without_daemon() {
        // Deterministic in local/dev environments where clockbound is absent.
        // This guards the initialization error path used by daemon fail-fast startup.
        let result =
            crate::clockbound::ClockBound::from_default_paths(Duration::from_millis(500), true);
        if let Ok(provider) = result {
            // If a test host actually has clockbound running, at least ensure provider is named as expected.
            assert_eq!(provider.name(), "clockbound");
            return;
        }
        assert!(matches!(result, Err(TimeError::ClockBound(_))));
    }
}
