//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

//! The one-line provider configuration every language binding accepts.
//!
//! A configuration is the provider's key followed by `name=value` settings,
//! separated by commas:
//!
//! ```text
//! shared-memory,max_uncertainty_us=1000
//! ntp,max_uncertainty_us=10000,address=127.0.0.1:323
//! assumed,max_offset_us=250000
//! ```

use std::net::SocketAddr;
use std::str::FromStr;
use std::time::Duration;

use crate::{AssumedConfig, NtpConfig, Provider, SharedMemoryConfig};

/// The environment variable that names a process's provider configuration.
pub const PROVIDER_VARIABLE: &str = "BASISTIME_PROVIDER";

/// Why a configuration line names no provider.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid provider configuration {line:?}: {reason}")]
pub struct ConfigError {
    /// The configuration as given.
    pub line: String,
    /// What is wrong with it.
    pub reason: &'static str,
}

impl FromStr for Provider {
    type Err = ConfigError;

    fn from_str(line: &str) -> Result<Self, Self::Err> {
        let fail = |reason| ConfigError { line: line.to_owned(), reason };
        let mut parts = line.split(',').map(str::trim);
        let key = parts.next().unwrap_or_default();
        let mut settings = Settings::default();
        for part in parts {
            let (name, value) = part.split_once('=').ok_or_else(|| fail("a setting lacks `=`"))?;
            settings.set(name, value).map_err(fail)?;
        }
        settings.provider(key).map_err(fail)
    }
}

impl Provider {
    /// Reads the configuration in `BASISTIME_PROVIDER`.
    pub fn from_env() -> Result<Self, ConfigError> {
        let line = std::env::var(PROVIDER_VARIABLE).map_err(|_| ConfigError {
            line: String::new(),
            reason: "BASISTIME_PROVIDER is not set",
        })?;
        line.parse()
    }
}

#[derive(Debug, Default)]
struct Settings {
    max_uncertainty: Option<Duration>,
    max_offset: Option<Duration>,
    address: Option<SocketAddr>,
}

impl Settings {
    fn set(&mut self, name: &str, value: &str) -> Result<(), &'static str> {
        match name {
            "max_uncertainty_us" => self.max_uncertainty = Some(micros(value)?),
            "max_offset_us" => self.max_offset = Some(micros(value)?),
            "address" => {
                self.address = Some(value.parse().map_err(|_| "address is not HOST:PORT")?);
            }
            _ => return Err("unknown setting"),
        }
        Ok(())
    }

    fn provider(self, key: &str) -> Result<Provider, &'static str> {
        let max_uncertainty = || self.max_uncertainty.ok_or("max_uncertainty_us is required");
        match key {
            "shared-memory" => Ok(Provider::SharedMemory(SharedMemoryConfig {
                max_uncertainty: max_uncertainty()?,
            })),
            "ntp" => Ok(Provider::Ntp(NtpConfig {
                address: self.address.unwrap_or(crate::ntp::DEFAULT_ADDRESS),
                max_uncertainty: max_uncertainty()?,
            })),
            "assumed" => Ok(Provider::Assumed(AssumedConfig {
                max_offset: self.max_offset.ok_or("max_offset_us is required")?,
            })),
            _ => Err("the provider must be shared-memory, ntp or assumed"),
        }
    }
}

fn micros(value: &str) -> Result<Duration, &'static str> {
    value.parse().map(Duration::from_micros).map_err(|_| "a duration must be whole microseconds")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Invariant: each provider's configuration line parses to that provider, and a malformed
    /// line names what is wrong.
    /// Witness: one valid line per provider and one line per refusal.
    #[test]
    fn configuration_lines_parse() {
        let ms = Duration::from_millis;
        let cases: [(&str, Result<Provider, &str>); 9] = [
            (
                "shared-memory,max_uncertainty_us=1000",
                Ok(Provider::SharedMemory(SharedMemoryConfig { max_uncertainty: ms(1) })),
            ),
            (
                "ntp, max_uncertainty_us=2000",
                Ok(Provider::Ntp(NtpConfig {
                    address: crate::ntp::DEFAULT_ADDRESS,
                    max_uncertainty: ms(2),
                })),
            ),
            (
                "ntp,max_uncertainty_us=1,address=[::1]:323",
                Ok(Provider::Ntp(NtpConfig {
                    address: "[::1]:323".parse().unwrap_or(crate::ntp::DEFAULT_ADDRESS),
                    max_uncertainty: Duration::from_micros(1),
                })),
            ),
            (
                "assumed,max_offset_us=5000",
                Ok(Provider::Assumed(AssumedConfig { max_offset: ms(5) })),
            ),
            (
                "clock,max_uncertainty_us=1",
                Err("the provider must be shared-memory, ntp or assumed"),
            ),
            ("ntp", Err("max_uncertainty_us is required")),
            ("assumed,max_uncertainty_us=1", Err("max_offset_us is required")),
            ("ntp,max_uncertainty_us", Err("a setting lacks `=`")),
            ("ntp,max_uncertainty_us=1ms", Err("a duration must be whole microseconds")),
        ];
        for (line, expected) in cases {
            let parsed = line.parse::<Provider>().map_err(|error| error.reason);
            assert_eq!(parsed, expected, "{line}");
        }
    }
}
