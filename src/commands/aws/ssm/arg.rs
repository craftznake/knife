use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub struct AwsSsmCommand {
    #[command(subcommand)]
    pub command: SsmSubCommand,
}

#[derive(Debug, Subcommand)]
#[command(rename_all = "kebab-case")]
pub enum SsmSubCommand {
    /// Start an SSM session.
    #[command(name = "start")]
    Start(StartArg),
}

#[derive(Debug, Args)]
pub struct StartArg {
    /// Instance ID to start a session with.
    #[arg(value_name = "INSTANCE-ID", add = crate::recents::completer("ec2"))]
    pub id: String,
}
