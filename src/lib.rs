use crate::commands::{
    AliasHandler, AwsHandler, Base64Handler, CommandHandler, EchoHandler, JwtHandler, KubeHandler,
    SessionHandler,
};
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
        Command::Completion(c) => {
            c.execute();
            Ok(())
        }
        Command::Echo(c) => EchoHandler::new(c).execute().await.map(drop),
        Command::Jwt(c) => JwtHandler::new(c).execute().await.map(drop),
        Command::Base64(c) => Base64Handler::new(c).execute().await.map(drop),
        Command::Aws(c) => AwsHandler::new(*c).execute().await.map(drop),
        Command::Alias(c) => AliasHandler::new(c).execute().await.map(drop),
        Command::Kube(c) => KubeHandler::new(c).execute().await.map(drop),
        Command::Session(c) => SessionHandler::new(c).execute().await.map(drop),
    };

    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Error: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
