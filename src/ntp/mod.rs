//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

//! An NTP daemon's tracking state, read with chronyd's command protocol
//! (version 6) over its command port.

mod wire;

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::detect::NtpProbe;
use crate::monotonic::Monotonic;
use crate::time::system_nanos;
use crate::{ClockReading, TimeError, TimeProvider};
use wire::Tracking;

/// The NTP daemon answers monitoring requests from localhost here unless `cmdport` moves it.
pub const DEFAULT_ADDRESS: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 323));

/// A local daemon answers in well under a millisecond, so a slower reply means it is gone.
const REPLY_DEADLINE: Duration = Duration::from_millis(100);

/// The kernel's frequency tolerance, the fastest the clock may drift while a reply is in flight.
const MAX_DRIFT: f64 = 500e-6;

/// Covers rounding in the protocol's 25-bit floats and in the conversion to nanoseconds.
const ROUNDING: Duration = Duration::from_nanos(1);

/// A reference clock is named for its driver unless configured otherwise, so a hardware clock reads "PHC".
const HARDWARE_CLOCK_PREFIX: &[u8; 3] = b"PHC";

const LEAP_UNSYNCHRONISED: u16 = 3;
const REFERENCE_LOCAL: u32 = 0x7F7F_0101;

/// Bounds the system clock with an NTP daemon's own error estimate.
///
/// Each reading asks the daemon for its tracking report and returns
/// `now ± (|offset| + root dispersion + root delay / 2)`. Refuses readings
/// while the daemon is unsynchronized, follows only its local reference, or
/// follows a hardware clock, whose own error the report leaves out.
#[derive(Debug)]
pub struct Ntp {
    channel: Mutex<Channel>,
    max_uncertainty: Duration,
    monotonic: Monotonic,
}

#[derive(Debug)]
struct Channel {
    socket: UdpSocket,
    sequence: u32,
}

impl Ntp {
    /// Connects to the NTP daemon on [`DEFAULT_ADDRESS`].
    pub fn local(max_uncertainty: Duration) -> Result<Self, TimeError> {
        Self::connect(DEFAULT_ADDRESS, max_uncertainty)
    }

    /// Connects to the daemon's command port at `address`, failing unless it answers.
    pub fn connect(address: SocketAddr, max_uncertainty: Duration) -> Result<Self, TimeError> {
        let any: SocketAddr = match address {
            SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
            SocketAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
        };
        let socket = UdpSocket::bind(any)?;
        socket.connect(address)?;
        socket.set_read_timeout(Some(REPLY_DEADLINE))?;
        let ntp = Self {
            channel: Mutex::new(Channel { socket, sequence: 0 }),
            max_uncertainty,
            monotonic: Monotonic::new(),
        };
        ntp.query()?;
        Ok(ntp)
    }

    fn query(&self) -> Result<(Tracking, Duration), TimeError> {
        // The socket holds no invariant a panicking reader could break.
        let mut channel = self.channel.lock().unwrap_or_else(PoisonError::into_inner);
        channel.sequence = channel.sequence.wrapping_add(1);
        let sent = Instant::now();
        channel.socket.send(&wire::tracking_request(channel.sequence))?;
        let mut reply = [0; wire::TRACKING_LEN];
        let len = channel.socket.recv(&mut reply)?;
        let tracking = wire::parse_tracking(&reply[..len], channel.sequence)?;
        Ok((tracking, sent.elapsed()))
    }

    fn read_tracking(&self) -> Result<ClockReading, TimeError> {
        let (tracking, round_trip) = self.query()?;
        let now = system_nanos()?;
        Ok(ClockReading::around(now, half_width(&tracking, round_trip)?))
    }
}

impl TimeProvider for Ntp {
    fn now_interval(&self) -> Result<ClockReading, TimeError> {
        self.monotonic.read(|| self.read_tracking())?.within(self.max_uncertainty)
    }

    fn name(&self) -> &'static str {
        "ntp"
    }
}

/// Reads the daemon once for detection: whether it follows a hardware clock, and the bound it proves.
pub(crate) fn probe(max_uncertainty: Duration) -> Result<NtpProbe, TimeError> {
    let ntp = Ntp::local(max_uncertainty)?;
    let (tracking, _) = ntp.query()?;
    Ok(NtpProbe {
        hardware_clock: is_hardware_clock(tracking.reference_id),
        bound: ntp.now_interval().map(|reading| reading.uncertainty() / 2),
    })
}

fn is_hardware_clock(reference_id: u32) -> bool {
    reference_id.to_be_bytes().starts_with(HARDWARE_CLOCK_PREFIX)
}

/// The daemon evaluates root dispersion at the moment it answers, so only the reply's flight adds drift.
fn half_width(tracking: &Tracking, round_trip: Duration) -> Result<Duration, TimeError> {
    if tracking.leap_status == LEAP_UNSYNCHRONISED {
        return Err(TimeError::Unsynchronized("the NTP daemon has no selected source"));
    }
    if tracking.reference_id == REFERENCE_LOCAL {
        return Err(TimeError::Unsynchronized(
            "the NTP daemon serves its local reference, not UTC",
        ));
    }
    if is_hardware_clock(tracking.reference_id) {
        return Err(TimeError::Unsynchronized(
            "the NTP daemon follows a hardware clock whose own error it does not count",
        ));
    }
    if !(tracking.root_delay >= 0.0 && tracking.root_dispersion >= 0.0) {
        return Err(TimeError::Protocol("root delay and dispersion must be non-negative"));
    }
    let seconds = tracking.correction.abs()
        + tracking.root_dispersion
        + tracking.root_delay / 2.0
        + round_trip.as_secs_f64() * MAX_DRIFT;
    let bound = Duration::try_from_secs_f64(seconds)
        .map_err(|_| TimeError::Protocol("the tracking bound is not a finite duration"))?;
    Ok(bound + ROUNDING)
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests fail immediately when a reading is refused")]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn tracking(correction: f64, root_delay: f64, root_dispersion: f64) -> Tracking {
        Tracking {
            reference_id: 0xA9FE_A97B,
            leap_status: 0,
            correction,
            root_delay,
            root_dispersion,
        }
    }

    /// Invariant: the bound is |offset| + dispersion + delay/2, plus drift over the round trip.
    /// Witness: offset -2us, delay 300us, dispersion 100us and a 1ms round trip give 252.5us.
    #[test]
    fn bound_sums_the_documented_terms() {
        let bound = half_width(&tracking(-2e-6, 300e-6, 100e-6), Duration::from_millis(1)).unwrap();
        let expected = Duration::from_nanos(252_500) + ROUNDING;
        assert!(bound.abs_diff(expected) < Duration::from_nanos(2), "{bound:?}");
    }

    /// Invariant: only a refclock named for the PHC driver counts as a hardware clock.
    /// Witness: "PHC0" and "PHC1" count, the NTP server 169.254.169.123 and "GPS" do not.
    #[test]
    fn hardware_clock_is_a_phc_reference() {
        assert!(is_hardware_clock(u32::from_be_bytes(*b"PHC0")));
        assert!(is_hardware_clock(u32::from_be_bytes(*b"PHC1")));
        assert!(!is_hardware_clock(0xA9FE_A97B));
        assert!(!is_hardware_clock(u32::from_be_bytes(*b"GPS\0")));
    }

    /// Invariant: an unsynchronized, local-only or hardware-clock daemon proves nothing about UTC.
    /// Witness: leap status 3, the 127.127.1.1 reference and a PHC0 reference each refuse.
    #[test]
    fn unsynchronized_and_local_refuse() {
        let unsynced = Tracking { leap_status: 3, ..tracking(0.0, 0.0, 0.0) };
        let local = Tracking { reference_id: REFERENCE_LOCAL, ..tracking(0.0, 0.0, 0.0) };
        let hardware =
            Tracking { reference_id: u32::from_be_bytes(*b"PHC0"), ..tracking(0.0, 0.0, 0.0) };
        for refused in [unsynced, local, hardware] {
            let result = half_width(&refused, Duration::ZERO);
            assert!(matches!(result, Err(TimeError::Unsynchronized(_))));
        }
    }

    /// Invariant: a negative or undefined term would shrink the bound, so it is refused.
    /// Witness: a negative delay, a negative dispersion and a NaN dispersion each fail.
    #[test]
    fn negative_terms_refuse() {
        for refused in
            [tracking(0.0, -1e-6, 0.0), tracking(0.0, 0.0, -1e-6), tracking(0.0, 0.0, f64::NAN)]
        {
            assert!(matches!(half_width(&refused, Duration::ZERO), Err(TimeError::Protocol(_))));
        }
        let infinite = tracking(f64::INFINITY, 0.0, 0.0);
        assert!(matches!(half_width(&infinite, Duration::ZERO), Err(TimeError::Protocol(_))));
    }

    /// Invariant: a reply parsed off the wire feeds the bound unchanged.
    /// Witness: a reply with offset 0.5s, delay 0.25s and dispersion 0.125s bounds at 0.75s.
    #[test]
    fn wire_reply_feeds_the_bound() {
        use wire::tests::{float, reply};
        let packet = reply(3, 1, 0, [float(1, 24), float(1, 23), float(1, 22)]);
        let parsed = wire::parse_tracking(&packet, 3).unwrap();
        let bound = half_width(&parsed, Duration::ZERO).unwrap();
        assert_eq!(bound, Duration::from_millis(750) + ROUNDING);
    }

    proptest! {
        /// Invariant: when the clock is within the daemon's claimed error, the interval contains true time.
        /// Witness: true time, offset and root terms are random, and the clock reads
        /// truth + correction + any error up to dispersion + delay/2.
        #[test]
        fn honest_tracking_contains_true_time(
            truth in 1_600_000_000_000_000_000i128..1_900_000_000_000_000_000,
            correction in -0.01f64..0.01,
            delay in 0.0f64..0.01,
            dispersion in 0.0f64..0.01,
            share in -1.0f64..1.0,
        ) {
            let error = share * (dispersion + delay / 2.0) + correction;
            // Rounding the simulated clock to whole nanoseconds is absorbed by the bound's slack.
            #[expect(clippy::cast_possible_truncation, reason = "errors stay below 0.03s")]
            let clock = truth + (error * 1e9).round() as i128;
            let bound = half_width(&tracking(correction, delay, dispersion), Duration::ZERO).unwrap();
            let reading = ClockReading::around(clock, bound);
            prop_assert!(reading.earliest.0 * 1_000 <= truth);
            prop_assert!(reading.latest.0 * 1_000 >= truth);
        }
    }
}
