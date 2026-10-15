mod cli;
mod commands;
mod config;
mod error;
mod limits;
mod port;
mod raw;
mod view;
mod watch;

use std::process::ExitCode;

use std::io;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use clap::parser::ValueSource;
use clap::{ArgMatches, CommandFactory, FromArgMatches};
use riden::{Device, LinkConfig, SerialTransport, DEFAULT_ADDRESS, DEFAULT_BAUD};

use cli::{Cli, Command, PresetOp, RawOp, WatchFormat};
use commands::{Output, Settings};
use error::{report, AppError, AppResult, Kind};
use limits::Source;

fn main() -> ExitCode {
    // clap reports its own usage errors (exit code 2) and handles --help.
    let matches = Cli::command().get_matches();
    let cli = Cli::from_arg_matches(&matches).expect("matches come from the same definition");
    // A bug must still end as exit code 1 with the error on stderr.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&cli, &matches)))
        .unwrap_or_else(|_| {
            Err(AppError::new(
                Kind::Internal,
                "internal error (this is a bug)",
            ))
        });
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            report(&err, cli.json);
            ExitCode::from(err.kind.exit_code())
        }
    }
}

fn connect(cli: &Cli, config: &config::Config) -> AppResult<(Device<SerialTransport>, String)> {
    let link = LinkConfig {
        baud: cli.baud.or(config.baud).unwrap_or(DEFAULT_BAUD),
        address: cli.address.or(config.address).unwrap_or(DEFAULT_ADDRESS),
        ..LinkConfig::default()
    };
    let explicit = port::pick(cli.port.clone(), config.port.clone());
    let path = port::resolve(explicit, &link)?;
    Ok((Device::open(&path, link)?, path))
}

/// A limit given on the command line or in the environment, with where it
/// came from.
fn cli_limit(matches: &ArgMatches, id: &str, value: Option<f64>) -> Option<(f64, Source)> {
    let source = match matches.value_source(id)? {
        ValueSource::EnvVariable => Source::Env,
        _ => Source::Flag,
    };
    value.map(|v| (v, source))
}

fn emit(out: &Output, json: bool) {
    if json {
        println!("{}", out.json);
    } else {
        println!("{}", out.human);
    }
}

fn watch_format(cli: &Cli, requested: Option<WatchFormat>) -> AppResult<WatchFormat> {
    match (cli.json, requested) {
        (true, None | Some(WatchFormat::Json)) => Ok(WatchFormat::Json),
        (true, Some(other)) => Err(AppError::usage(format!(
            "--json conflicts with --format {}",
            format!("{other:?}").to_lowercase()
        ))),
        (false, requested) => Ok(requested.unwrap_or(WatchFormat::Human)),
    }
}

fn run(cli: &Cli, matches: &ArgMatches) -> AppResult<()> {
    let config = config::load(cli.config.as_deref())?;
    let settings = Settings {
        max_voltage: limits::first(
            cli_limit(matches, "max_voltage", cli.max_voltage),
            config.max_voltage,
        ),
        max_current: limits::first(
            cli_limit(matches, "max_current", cli.max_current),
            config.max_current,
        ),
        force: cli.force,
    };

    // Everything that can be checked without a device is checked first, so
    // mistakes are usage errors even when nothing is connected.
    match &cli.command {
        Command::Set { voltage, current } => commands::check_set_args(*voltage, *current)?,
        Command::Raw {
            op: RawOp::Read { count, .. },
        } => raw::check_read_args(*count)?,
        Command::Raw {
            op: RawOp::Write { .. },
        } => raw::check_write_allowed(cli.force)?,
        _ => {}
    }
    let watch_format = match &cli.command {
        Command::Watch { format, .. } => Some(watch_format(cli, *format)?),
        _ => None,
    };

    let (mut dev, port) = connect(cli, &config)?;
    let output = match &cli.command {
        Command::Raw {
            op: RawOp::Read { register, count },
        } => {
            return raw::read(&mut dev, *register, *count, cli.json);
        }
        Command::Raw {
            op: RawOp::Write { register, value },
        } => {
            return raw::write(&mut dev, *register, *value, cli.json);
        }
        Command::Info => commands::info(&mut dev, &port, &settings)?,
        Command::Status => commands::status(&mut dev)?,
        Command::Set { voltage, current } => commands::set(
            &mut dev,
            &settings,
            *voltage,
            *current,
            commands::CHECK_SETTLE,
        )?,
        Command::On => commands::on(&mut dev, &settings, commands::CHECK_SETTLE)?,
        Command::Off => commands::off(&mut dev)?,
        Command::Preset { op: PresetOp::List } => commands::preset_list(&mut dev)?,
        Command::Preset {
            op: PresetOp::Save { slot },
        } => commands::preset_save(&mut dev, *slot)?,
        Command::Preset {
            op: PresetOp::Recall { slot },
        } => commands::preset_recall(&mut dev, &settings, *slot)?,
        Command::Watch {
            interval, count, ..
        } => {
            let stop = Arc::new(AtomicBool::new(false));
            let flag = stop.clone();
            ctrlc::set_handler(move || flag.store(true, std::sync::atomic::Ordering::Relaxed))
                .map_err(|e| AppError::new(Kind::Internal, e.to_string()))?;
            let opts = watch::Options {
                interval: *interval,
                count: *count,
                format: watch_format.expect("computed for watch"),
            };
            return watch::run(
                &mut dev,
                &opts,
                &mut watch::SystemClock::new(),
                &mut io::stdout().lock(),
                &mut io::stderr().lock(),
                &stop,
            );
        }
    };
    emit(&output, cli.json);
    Ok(())
}
