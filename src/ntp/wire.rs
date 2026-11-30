//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

//! The tracking request and reply of chronyd's command protocol, version 6.

use crate::TimeError;

const PROTOCOL_VERSION: u8 = 6;
const PACKET_REQUEST: u8 = 1;
const PACKET_REPLY: u8 = 2;
const COMMAND_TRACKING: u16 = 33;
const REPLY_TRACKING: u16 = 5;
const STATUS_SUCCESS: u16 = 0;
const REPLY_HEADER_LEN: usize = 28;

/// The daemon drops a request shorter than its reply, so the request is padded to the reply's length.
pub(crate) const TRACKING_LEN: usize = REPLY_HEADER_LEN + 76;

/// The tracking fields the bound needs. Times are in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Tracking {
    pub(crate) reference_id: u32,
    pub(crate) leap_status: u16,
    pub(crate) correction: f64,
    pub(crate) root_delay: f64,
    pub(crate) root_dispersion: f64,
}

pub(crate) fn tracking_request(sequence: u32) -> [u8; TRACKING_LEN] {
    let mut packet = [0; TRACKING_LEN];
    packet[0] = PROTOCOL_VERSION;
    packet[1] = PACKET_REQUEST;
    packet[4..6].copy_from_slice(&COMMAND_TRACKING.to_be_bytes());
    packet[8..12].copy_from_slice(&sequence.to_be_bytes());
    packet
}

pub(crate) fn parse_tracking(reply: &[u8], sequence: u32) -> Result<Tracking, TimeError> {
    if reply.len() < TRACKING_LEN {
        return Err(TimeError::Protocol("the tracking reply is too short"));
    }
    if reply[0] != PROTOCOL_VERSION || reply[1] != PACKET_REPLY {
        return Err(TimeError::Protocol("the reply is not a version 6 command reply"));
    }
    if u16_at(reply, 4) != COMMAND_TRACKING || u16_at(reply, 6) != REPLY_TRACKING {
        return Err(TimeError::Protocol("the reply is not a tracking report"));
    }
    if u16_at(reply, 8) != STATUS_SUCCESS {
        return Err(TimeError::Protocol("the daemon refused the tracking request"));
    }
    if u32_at(reply, 16) != sequence {
        return Err(TimeError::Protocol("the reply answers another request"));
    }
    let data = &reply[REPLY_HEADER_LEN..];
    Ok(Tracking {
        reference_id: u32_at(data, 0),
        leap_status: u16_at(data, 26),
        correction: float_at(data, 40),
        root_delay: float_at(data, 64),
        root_dispersion: float_at(data, 68),
    })
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// The protocol's float: a 7-bit signed exponent over a 25-bit signed coefficient, `coef * 2^(exp - 25)`.
fn float_at(bytes: &[u8], at: usize) -> f64 {
    let raw = i32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let exponent = raw >> 25;
    let coefficient = (raw << 7) >> 7;
    f64::from(coefficient) * 2f64.powi(exponent - 25)
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests fail immediately when a reply is refused")]
pub(crate) mod tests {
    use super::*;

    /// Encodes `coefficient * 2^(exponent - 25)` the way the protocol lays it out.
    pub(crate) fn float(coefficient: i32, exponent: i32) -> [u8; 4] {
        ((exponent << 25) | (coefficient & 0x01FF_FFFF)).to_be_bytes()
    }

    /// A well-formed tracking reply with the given fields.
    pub(crate) fn reply(
        sequence: u32,
        reference_id: u32,
        leap: u16,
        fields: [[u8; 4]; 3],
    ) -> Vec<u8> {
        let mut packet = vec![0; TRACKING_LEN];
        packet[0] = PROTOCOL_VERSION;
        packet[1] = PACKET_REPLY;
        packet[4..6].copy_from_slice(&COMMAND_TRACKING.to_be_bytes());
        packet[6..8].copy_from_slice(&REPLY_TRACKING.to_be_bytes());
        packet[16..20].copy_from_slice(&sequence.to_be_bytes());
        let data = REPLY_HEADER_LEN;
        packet[data..data + 4].copy_from_slice(&reference_id.to_be_bytes());
        packet[data + 26..data + 28].copy_from_slice(&leap.to_be_bytes());
        packet[data + 40..data + 44].copy_from_slice(&fields[0]);
        packet[data + 64..data + 68].copy_from_slice(&fields[1]);
        packet[data + 68..data + 72].copy_from_slice(&fields[2]);
        packet
    }

    /// Invariant: the request carries version, type, command and sequence where the daemon reads them.
    /// Witness: the header bytes of a request for sequence 0x01020304.
    #[test]
    fn request_header_layout() {
        let packet = tracking_request(0x0102_0304);
        assert_eq!(packet[..12], [6, 1, 0, 0, 0, 33, 0, 0, 1, 2, 3, 4]);
        assert!(packet[12..].iter().all(|&byte| byte == 0));
        assert_eq!(packet.len(), 104);
    }

    /// Invariant: floats decode sign, exponent and coefficient as the protocol encodes them.
    /// Witness: 1.0, -1.0, 0.75, 2^-20 and 2^-37 decode exactly.
    #[test]
    fn floats_decode_exactly() {
        let decode = |bytes: [u8; 4]| float_at(&bytes, 0);
        assert!((decode(float(1, 25)) - 1.0).abs() < f64::EPSILON);
        assert!((decode(float(-1, 25)) + 1.0).abs() < f64::EPSILON);
        assert!((decode(float(3, 23)) - 0.75).abs() < f64::EPSILON);
        assert!((decode(float(1, 5)) - 2f64.powi(-20)).abs() < f64::EPSILON);
        assert!((decode(float(1, -12)) - 2f64.powi(-37)).abs() < f64::EPSILON);
    }

    /// Invariant: a well-formed reply yields the fields at their offsets.
    /// Witness: correction -0.5, delay 0.25 and dispersion 0.125 come back as sent.
    #[test]
    fn reply_fields_round_trip() {
        let packet = reply(7, 0xA9FE_A97B, 0, [float(-1, 24), float(1, 23), float(1, 22)]);
        let tracking = parse_tracking(&packet, 7).unwrap();
        assert_eq!(tracking.reference_id, 0xA9FE_A97B);
        assert_eq!(tracking.leap_status, 0);
        assert!((tracking.correction + 0.5).abs() < f64::EPSILON);
        assert!((tracking.root_delay - 0.25).abs() < f64::EPSILON);
        assert!((tracking.root_dispersion - 0.125).abs() < f64::EPSILON);
    }

    /// Invariant: every malformed reply is refused before its fields are trusted.
    /// Witness: a short reply, a wrong version, a wrong reply type, a failure status and a
    /// stale sequence each fail.
    #[test]
    fn malformed_replies_are_refused() {
        let good = reply(7, 1, 0, [float(0, 0); 3]);
        let mutate = |at: usize, value: u8| {
            let mut packet = good.clone();
            packet[at] = value;
            parse_tracking(&packet, 7)
        };
        assert!(parse_tracking(&good[..TRACKING_LEN - 1], 7).is_err());
        assert!(mutate(0, 5).is_err());
        assert!(mutate(1, 1).is_err());
        assert!(mutate(5, 34).is_err());
        assert!(mutate(7, 6).is_err());
        assert!(mutate(9, 1).is_err());
        assert!(parse_tracking(&good, 8).is_err());
        assert!(parse_tracking(&good, 7).is_ok());
    }
}
