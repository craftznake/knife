#[cfg(not(unix))]
compile_error!("knife supports Unix only");

use crate::{commands::utils::setup_ctrlc, error::KnifeError};
use args::{Command, KnifeArgs};
use clap::{CommandFactory, Parser};

pub mod args;
pub mod commands;
pub mod error;

mod aliases;
mod aws_profiles;
mod fsutil;
mod hc;
mod kubeconfig;
mod paths;
mod recents;
mod sessions;
mod shells;

pub async fn run() -> std::process::ExitCode {
    reset_sigpipe();
    setup_ctrlc();

    clap_complete::CompleteEnv::with_factory(KnifeArgs::command)
        .bin("knife")
        .complete();

    let args = KnifeArgs::parse();
    init_tracing(args.verbose);

    let result = match args.command {
        Command::Completion(c) => c.execute(),
        Command::Jwt(c) => commands::jwt::run(c),
        Command::Echo(c) => commands::echo::run(c).await,
        Command::Base64(c) => commands::base64::run(c),
        Command::Aws(c) => commands::aws::run(c).await,
        Command::Alias(c) => commands::alias::run(c),
        Command::Kube(c) => commands::kube::run(c),
        Command::Profile(c) => commands::profile::run(c),
        Command::Session(c) => commands::session::run(c),
        Command::Login(c) => c.execute(),
        Command::Logout(c) => c.execute(),
        Command::Prompt(c) => c.execute(),
    };

    match result {
        Ok(_) => std::process::ExitCode::SUCCESS,
        Err(e @ KnifeError::Cancelled) => {
            eprintln!("Selection cancelled");
            std::process::ExitCode::from(e.exit_code())
        }
        Err(e) => {
            eprintln!("Error: {e}");
            let mut src = std::error::Error::source(&e);
            while let Some(s) = src {
                eprintln!(" cause by {s}");
                src = s.source();
            }
            std::process::ExitCode::from(e.exit_code())
        }
    }
}

fn init_tracing(verbose: u8) {
    use tracing_subscriber::{EnvFilter, fmt};
    let default = match verbose {
        // Only knife's own logs by default; the AWS SDK is noisy (it logs a
        // WARN per failed IMDS lookup). `-vv` adds the SDK, `KNIFE_LOG` overrides.
        0 => "knife=warn",
        1 => "knife=debug",
        2 => "knife=trace,aws_config=debug",
        _ => "debug",
    };
    let filter = EnvFilter::try_from_env("KNIFE_LOG").unwrap_or_else(|_| EnvFilter::new(default));
    fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr) // keep stdout clean for piping
        .with_target(false)
        .without_time()
        .init();
}

#[cfg(unix)]
fn reset_sigpipe() {
    use nix::sys::signal::{SigHandler, Signal, signal};
    // SAFETY: SigDfl installs no Rust handler, and restoring the default
    // disposition is idempotent, so it is sound even if other threads exist.
    unsafe {
        let _ = signal(Signal::SIGPIPE, SigHandler::SigDfl);
    }
}

#[cfg(not(unix))]
fn reset_sigpipe() {}
