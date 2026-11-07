use crate::error::KnifeError;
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
mod recents;
mod sessions;
mod shells;

pub async fn run() -> std::process::ExitCode {
    #[cfg(unix)]
    unsafe {
        // Reset SIGPIPE to default behavior to avoid panic on broken pipe
        // NOTE, This is expected behavior.
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }

    clap_complete::CompleteEnv::with_factory(KnifeArgs::command)
        .bin("knife")
        .complete();
    let args = KnifeArgs::parse();

    let result = match args.command {
        Command::Completion(c) => c.execute().map(drop),
        Command::Jwt(c) => commands::jwt::run(c).map(drop),
        Command::Echo(c) => commands::echo::run(c).await.map(drop),
        Command::Base64(c) => commands::base64::run(c).map(drop),
        Command::Aws(c) => commands::aws::run(c).await.map(drop),
        Command::Alias(c) => commands::alias::run(c).map(drop),
        Command::Kube(c) => commands::kube::run(c).map(drop),
        Command::Session(c) => commands::session::run(c).map(drop),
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
