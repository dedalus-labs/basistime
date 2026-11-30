//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

//! Setup-time choice of the tightest provider this host supports.
//!
//! Detection runs once, when a deployment is configured. The application then
//! opens exactly the [`Provider`] it was configured with, and a running
//! provider never switches source. The shared-memory probe reads the
//! `ClockBound` 2.x segment; the NTP probe speaks chronyd's command protocol.

use std::fmt;
use std::net::SocketAddr;
use std::time::Duration;

use crate::{Assumed, Ntp, TimeError, TimeProvider};

/// The provider an application is configured with, named by where its bound comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    /// A bounded-time daemon publishing intervals in shared memory (NTP or PTP underneath).
    SharedMemory(SharedMemoryConfig),
    /// An NTP daemon's tracking state: root distance plus drift since its last update.
    Ntp(NtpConfig),
    /// A bound asserted by configuration, for tests and local mode. Detection never chooses it.
    Assumed(AssumedConfig),
}

/// How the host's clock is synchronized underneath the chosen provider. Reported, never configured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sync {
    /// The bound includes a hardware clock's published error bound.
    Ptp,
    /// The bound comes from network time exchanges alone.
    Ntp,
}

/// Configuration for [`crate::SharedMemory`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharedMemoryConfig {
    /// Widest interval a reading may return.
    pub max_uncertainty: Duration,
}

/// Configuration for [`Ntp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NtpConfig {
    /// The daemon's command port, usually [`crate::ntp::DEFAULT_ADDRESS`].
    pub address: SocketAddr,
    /// Widest interval a reading may return.
    pub max_uncertainty: Duration,
}

/// Configuration for [`Assumed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssumedConfig {
    /// Asserted distance of the local clock from true time.
    pub max_offset: Duration,
}

impl Provider {
    /// The configuration key that names this provider, and its name in logs.
    pub const fn key(&self) -> &'static str {
        match self {
            Self::SharedMemory(_) => "shared-memory",
            Self::Ntp(_) => "ntp",
            Self::Assumed(_) => "assumed",
        }
    }

    /// Opens this provider, failing if its source cannot be read.
    pub fn open(&self) -> Result<Box<dyn TimeProvider>, TimeError> {
        match *self {
            #[cfg(target_os = "linux")]
            Self::SharedMemory(config) => {
                Ok(Box::new(crate::SharedMemory::open(config.max_uncertainty)?))
            }
            #[cfg(not(target_os = "linux"))]
            Self::SharedMemory(_) => Err(TimeError::Unsynchronized("shared memory is Linux only")),
            Self::Ntp(config) => {
                Ok(Box::new(Ntp::connect(config.address, config.max_uncertainty)?))
            }
            Self::Assumed(config) => Ok(Box::new(Assumed::new(config.max_offset))),
        }
    }
}

/// A source detection tries, in preference order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Candidate {
    /// Shared memory whose daemon follows a hardware clock, as on AWS precision-time instances.
    SharedMemoryPtp,
    /// Shared memory over network time.
    SharedMemory,
    /// The NTP daemon alone.
    Ntp,
}

/// Why a candidate was passed over.
#[derive(Debug)]
pub enum Refusal {
    /// The source refused or could not be read.
    Source(TimeError),
    /// Shared memory works, but its daemon does not follow a hardware clock.
    NoHardwareClock,
    /// Shared memory itself refused, as its own probe reports.
    SharedMemoryRefused,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(error) => error.fmt(f),
            Self::NoHardwareClock => {
                f.write_str("the time daemon does not follow a hardware clock")
            }
            Self::SharedMemoryRefused => {
                f.write_str("shared memory refused, as its own probe reports")
            }
        }
    }
}

/// One candidate's outcome: the half-width it proved, or why it was refused.
#[derive(Debug)]
pub struct Probe {
    /// The candidate tried.
    pub candidate: Candidate,
    /// The proved half-width, or the refusal.
    pub outcome: Result<Duration, Refusal>,
}

/// The chosen provider, its synchronization, and every probe that led to it.
#[derive(Debug)]
pub struct Detection {
    /// The first candidate that proved a bound, as a provider to configure.
    pub chosen: Provider,
    /// How the chosen provider's clock is synchronized.
    pub sync: Sync,
    /// Every candidate's outcome, in preference order.
    pub reasons: Vec<Probe>,
}

/// No candidate proved a bound within the limit.
#[derive(Debug, thiserror::Error)]
#[error("no time source on this host proves a bound; configure one explicitly")]
pub struct Undetected {
    /// Every candidate's refusal, in preference order.
    pub reasons: Vec<Probe>,
}

/// What the NTP daemon reported: whether it follows a hardware clock, and the bound it proves.
#[derive(Debug)]
pub(crate) struct NtpProbe {
    pub(crate) hardware_clock: bool,
    pub(crate) bound: Result<Duration, TimeError>,
}

/// Probes shared memory and the NTP daemon and names the tightest provider within `max_uncertainty`.
pub fn detect(max_uncertainty: Duration) -> Result<Detection, Undetected> {
    decide(
        probe_shared_memory(max_uncertainty),
        crate::ntp::probe(max_uncertainty),
        max_uncertainty,
    )
}

#[cfg(target_os = "linux")]
fn probe_shared_memory(max_uncertainty: Duration) -> Result<Duration, TimeError> {
    let reading = crate::SharedMemory::open(max_uncertainty)?.now_interval()?;
    Ok(reading.uncertainty() / 2)
}

#[cfg(not(target_os = "linux"))]
fn probe_shared_memory(_: Duration) -> Result<Duration, TimeError> {
    Err(TimeError::Unsynchronized("shared memory is Linux only"))
}

fn decide(
    shared_memory: Result<Duration, TimeError>,
    ntp: Result<NtpProbe, TimeError>,
    max_uncertainty: Duration,
) -> Result<Detection, Undetected> {
    let hardware_clock = matches!(ntp, Ok(NtpProbe { hardware_clock: true, .. }));
    let (ptp, network) = match shared_memory {
        Ok(bound) if hardware_clock => (Ok(bound), Ok(bound)),
        Ok(bound) => (Err(Refusal::NoHardwareClock), Ok(bound)),
        Err(error) => (Err(Refusal::SharedMemoryRefused), Err(Refusal::Source(error))),
    };
    let reasons = vec![
        Probe { candidate: Candidate::SharedMemoryPtp, outcome: ptp },
        Probe { candidate: Candidate::SharedMemory, outcome: network },
        Probe {
            candidate: Candidate::Ntp,
            outcome: ntp.and_then(|probe| probe.bound).map_err(Refusal::Source),
        },
    ];
    let Some(first) = reasons.iter().find(|probe| probe.outcome.is_ok()) else {
        return Err(Undetected { reasons });
    };
    let shared_memory = Provider::SharedMemory(SharedMemoryConfig { max_uncertainty });
    let (chosen, sync) = match first.candidate {
        Candidate::SharedMemoryPtp => (shared_memory, Sync::Ptp),
        Candidate::SharedMemory => (shared_memory, Sync::Ntp),
        Candidate::Ntp => (
            Provider::Ntp(NtpConfig { address: crate::ntp::DEFAULT_ADDRESS, max_uncertainty }),
            Sync::Ntp,
        ),
    };
    Ok(Detection { chosen, sync, reasons })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_millis(10);
    const SHARED: Duration = Duration::from_micros(40);
    const NTP: Duration = Duration::from_micros(500);

    /// A fake source: down, up over network time, or up while the daemon follows a hardware clock.
    #[derive(Debug, Clone, Copy)]
    enum Fake {
        Down,
        Up,
        UpOnHardwareClock,
    }

    fn shared_memory(fake: Fake) -> Result<Duration, TimeError> {
        match fake {
            Fake::Down => Err(TimeError::Unsynchronized("no segment")),
            Fake::Up | Fake::UpOnHardwareClock => Ok(SHARED),
        }
    }

    /// The NTP provider refuses a hardware-clock reference, so that fake reports a refusal.
    fn ntp(fake: Fake) -> Result<NtpProbe, TimeError> {
        match fake {
            Fake::Down => Err(TimeError::Unsynchronized("no daemon")),
            Fake::Up => Ok(NtpProbe { hardware_clock: false, bound: Ok(NTP) }),
            Fake::UpOnHardwareClock => Ok(NtpProbe {
                hardware_clock: true,
                bound: Err(TimeError::Unsynchronized("hardware clock")),
            }),
        }
    }

    fn widths(reasons: &[Probe]) -> Vec<Option<Duration>> {
        reasons.iter().map(|probe| probe.outcome.as_ref().ok().copied()).collect()
    }

    /// Invariant: detection picks the first candidate in preference order that proves a bound,
    /// reports its synchronization and every candidate, and never picks `Assumed`.
    /// Witness: every combination of fake shared memory and a fake NTP daemon, with the expected
    /// choice, sync and the half-width each probe reports.
    #[test]
    fn detection_follows_preference_order() {
        let shared = Some((
            Provider::SharedMemory(SharedMemoryConfig { max_uncertainty: LIMIT }),
            Sync::Ptp,
        ));
        let shared_ntp = shared.map(|(provider, _)| (provider, Sync::Ntp));
        let ntp_config = NtpConfig { address: crate::ntp::DEFAULT_ADDRESS, max_uncertainty: LIMIT };
        let ntp_only = Some((Provider::Ntp(ntp_config), Sync::Ntp));
        let cases = [
            (Fake::Up, Fake::UpOnHardwareClock, shared, [Some(SHARED), Some(SHARED), None]),
            (Fake::Up, Fake::Up, shared_ntp, [None, Some(SHARED), Some(NTP)]),
            (Fake::Up, Fake::Down, shared_ntp, [None, Some(SHARED), None]),
            (Fake::Down, Fake::UpOnHardwareClock, None, [None, None, None]),
            (Fake::Down, Fake::Up, ntp_only, [None, None, Some(NTP)]),
            (Fake::Down, Fake::Down, None, [None, None, None]),
        ];
        for (shared_fake, ntp_fake, expected, expected_widths) in cases {
            let result = decide(shared_memory(shared_fake), ntp(ntp_fake), LIMIT);
            let (chosen, reasons) = match result {
                Ok(detection) => (Some((detection.chosen, detection.sync)), detection.reasons),
                Err(undetected) => (None, undetected.reasons),
            };
            let case = format!("{shared_fake:?} {ntp_fake:?}");
            assert_eq!(chosen, expected, "{case}");
            assert_eq!(widths(&reasons), expected_widths, "{case}");
            let order: Vec<Candidate> = reasons.iter().map(|probe| probe.candidate).collect();
            assert_eq!(
                order,
                [Candidate::SharedMemoryPtp, Candidate::SharedMemory, Candidate::Ntp]
            );
        }
    }

    /// Invariant: a configured provider opens exactly that provider, named by its key.
    /// Witness: an `Assumed` configuration opens a provider named "assumed".
    #[test]
    fn configured_provider_opens_itself() {
        let provider = Provider::Assumed(AssumedConfig { max_offset: Duration::from_millis(1) });
        assert_eq!(provider.key(), "assumed");
        assert_eq!(provider.open().map(|opened| opened.name()).ok(), Some(provider.key()));
    }
}
