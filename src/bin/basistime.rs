//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

//! The basistime command line, for scripts in any language.
//!
//! - `basistime detect [--max-uncertainty-ms N]` probes this host's sources and names the
//!   provider to configure.
//! - `basistime now --provider shared-memory|ntp|assumed [--max-uncertainty-ms N]
//!   [--max-offset-ms N] [--address HOST:PORT] [--json]` reads the configured provider once.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command line tool reports on its streams"
)]

use std::net::SocketAddr;
use std::process::ExitCode;
use std::time::Duration;

use basistime::{
    AssumedConfig, Detection, NtpConfig, Probe, Provider, SharedMemoryConfig, Undetected, detect,
    ntp,
};

const USAGE: &str = "usage: basistime detect [--max-uncertainty-ms N]
       basistime now --provider shared-memory|ntp|assumed [--max-uncertainty-ms N]
                     [--max-offset-ms N] [--address HOST:PORT] [--json]";

/// The widest interval either command accepts unless told otherwise.
const DEFAULT_MAX_UNCERTAINTY: Duration = Duration::from_secs(1);

/// Everything the two commands read from the command line.
struct Options {
    provider: Option<String>,
    max_uncertainty: Duration,
    max_offset: Option<Duration>,
    address: SocketAddr,
    json: bool,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        return usage("missing command");
    };
    let options = match parse(rest) {
        Ok(options) => options,
        Err(message) => return usage(&message),
    };
    match command.as_str() {
        "detect" => run_detect(&options),
        "now" => run_now(&options),
        other => usage(&format!("unknown command {other}")),
    }
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        provider: None,
        max_uncertainty: DEFAULT_MAX_UNCERTAINTY,
        max_offset: None,
        address: ntp::DEFAULT_ADDRESS,
        json: false,
    };
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--provider" => options.provider = Some(value()?.clone()),
            "--max-uncertainty-ms" => options.max_uncertainty = millis(value()?)?,
            "--max-offset-ms" => options.max_offset = Some(millis(value()?)?),
            "--address" => {
                options.address =
                    value()?.parse().map_err(|_| format!("{flag} needs HOST:PORT"))?;
            }
            "--json" => options.json = true,
            other => return Err(format!("unknown flag {other}")),
        }
    }
    Ok(options)
}

fn millis(text: &str) -> Result<Duration, String> {
    text.parse().map(Duration::from_millis).map_err(|_| format!("{text} is not whole milliseconds"))
}

fn run_detect(options: &Options) -> ExitCode {
    match detect(options.max_uncertainty) {
        Ok(Detection { chosen, sync, reasons }) => {
            report(&reasons);
            println!("chosen: {} (sync {sync:?})", chosen.key());
            ExitCode::SUCCESS
        }
        Err(undetected @ Undetected { .. }) => {
            report(&undetected.reasons);
            eprintln!("{undetected}");
            ExitCode::FAILURE
        }
    }
}

fn report(reasons: &[Probe]) {
    for probe in reasons {
        match &probe.outcome {
            Ok(half_width) => println!("{:?}: ±{half_width:?}", probe.candidate),
            Err(refusal) => println!("{:?}: refused: {refusal}", probe.candidate),
        }
    }
}

fn configured(options: &Options) -> Result<Provider, String> {
    let max_uncertainty = options.max_uncertainty;
    match options.provider.as_deref() {
        Some("shared-memory") => Ok(Provider::SharedMemory(SharedMemoryConfig { max_uncertainty })),
        Some("ntp") => Ok(Provider::Ntp(NtpConfig { address: options.address, max_uncertainty })),
        Some("assumed") => {
            let max_offset = options.max_offset.ok_or("assumed needs --max-offset-ms")?;
            Ok(Provider::Assumed(AssumedConfig { max_offset }))
        }
        Some(other) => Err(format!("unknown provider {other}")),
        None => Err("now needs --provider".to_owned()),
    }
}

fn run_now(options: &Options) -> ExitCode {
    let provider = match configured(options) {
        Ok(provider) => provider,
        Err(message) => return usage(&message),
    };
    let reading = match provider.open().and_then(|opened| opened.now_interval()) {
        Ok(reading) => reading,
        Err(error) => {
            eprintln!("{}: {error}", provider.key());
            return ExitCode::FAILURE;
        }
    };
    let (earliest, latest) = (reading.earliest.0, reading.latest.0);
    let half_width_ns = reading.uncertainty().as_nanos() / 2;
    let name = provider.key();
    if options.json {
        println!(
            r#"{{"provider":"{name}","earliest_us":{earliest},"latest_us":{latest},"half_width_ns":{half_width_ns}}}"#
        );
    } else {
        println!(
            "provider {name}\nearliest_us {earliest}\nlatest_us {latest}\nhalf_width_ns {half_width_ns}"
        );
    }
    ExitCode::SUCCESS
}

fn usage(message: &str) -> ExitCode {
    eprintln!("{message}\n{USAGE}");
    ExitCode::from(2)
}
