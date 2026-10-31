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
    AWSHandler, AliasHandler, Base64Handler, CommandHandler, EchoHandler, JWTHandler, KubeHandler,
    SessionHandler,
};

#[tokio::main]
async fn main() {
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

    match args.command {
        Command::Completion(completion_cmd) => {
            completion_cmd.execute();
        }
        Command::Echo(echo_cmd) => {
            let echo_handler = EchoHandler::new(echo_cmd);
            let _ = echo_handler.execute().await;
        }
        Command::Jwt(jwt_cmd) => {
            let jwt_handler = JWTHandler::new(jwt_cmd);
            match jwt_handler.execute().await {
                Ok(_output) => {
                    std::process::exit(0);
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Command::Base64(base64_cmd) => {
            let base64_handler = Base64Handler::new(base64_cmd);
            match base64_handler.execute().await {
                Ok(_output) => {
                    std::process::exit(0);
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Command::Aws(aws_cmd) => {
            let aws_handler = AWSHandler::new(aws_cmd);
            match aws_handler.execute().await {
                Ok(_output) => {
                    std::process::exit(0);
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Command::Alias(alias_cmd) => {
            let alias_handler = AliasHandler::new(alias_cmd);
            match alias_handler.execute().await {
                Ok(_output) => {
                    std::process::exit(0);
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Command::Kube(kube_cmd) => {
            let kube_handler = KubeHandler::new(kube_cmd);
            match kube_handler.execute().await {
                Ok(_output) => {
                    std::process::exit(0);
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Command::Session(session_cmd) => {
            let session_handler = SessionHandler::new(session_cmd);
            match session_handler.execute().await {
                Ok(_output) => {
                    std::process::exit(0);
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
    }
}
