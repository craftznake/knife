mod aliases;
mod args;
mod aws_profiles;
mod commands;
mod fsutil;
mod hc;
mod kubeconfig;
mod recents;
mod sessions;
mod shells;

use args::{Command, KnifeArgs};
use clap::{CommandFactory, Parser};

use crate::commands::{
    AliasHandler, AwsHandler, Base64Handler, CommandHandler, EchoHandler, JwtHandler, KubeHandler,
    SessionHandler,
};
use anyhow::Result;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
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

    let result: Result<(), Box<dyn std::error::Error>> = match args.command {
        Command::Completion(completion_cmd) => {
            completion_cmd.execute();
            Ok(())
        }
        Command::Echo(echo_cmd) => {
            let echo_handler = EchoHandler::new(echo_cmd);
            let _ = echo_handler.execute().await?;
            Ok(())
        }
        Command::Jwt(jwt_cmd) => {
            let jwt_handler = JwtHandler::new(jwt_cmd);
            let _ = jwt_handler.execute().await?;
            Ok(())
        }
        Command::Base64(base64_cmd) => {
            let base64_handler = Base64Handler::new(base64_cmd);
            let _ = base64_handler.execute().await?;
            Ok(())
        }
        Command::Aws(aws_cmd) => {
            let aws_handler = AwsHandler::new(aws_cmd);
            let _ = aws_handler.execute().await?;
            Ok(())
        }
        Command::Alias(alias_cmd) => {
            let alias_handler = AliasHandler::new(alias_cmd);
            let _ = alias_handler.execute().await?;
            Ok(())
        }
        Command::Kube(kube_cmd) => {
            let kube_handler = KubeHandler::new(kube_cmd);
            let _ = kube_handler.execute().await?;
            Ok(())
        }
        Command::Session(session_cmd) => {
            let session_handler = SessionHandler::new(session_cmd);
            let _ = session_handler.execute().await?;
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    }
    return Ok(());
}
