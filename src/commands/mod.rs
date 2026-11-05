pub mod alias;
pub mod aws;
pub mod base64;
pub mod echo;
pub mod jwt;
pub mod kube;
pub mod output;
pub mod session;
pub mod utils;

pub use alias::arg::AliasCommand;
pub use aws::arg::AwsCommand;
pub use base64::arg::Base64Command;
pub use echo::arg::EchoCommand;
pub use jwt::arg::JwtCommand;
pub use kube::arg::KubeCommand;
pub use session::arg::SessionCommand;

pub use alias::handler::AliasHandler;
pub use aws::handler::AwsHandler;
pub use base64::handler::Base64Handler;
pub use echo::handler::EchoHandler;
pub use jwt::handler::JwtHandler;
pub use kube::handler::KubeHandler;
pub use session::handler::SessionHandler;

#[allow(async_fn_in_trait)]
pub trait CommandHandler {
    async fn execute(self) -> Result<Output, Box<dyn std::error::Error>>;
}

// Re-export output types
pub use output::Output;
