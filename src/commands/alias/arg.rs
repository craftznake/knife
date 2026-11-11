use clap::{Args, Subcommand};

/// Inspect the AWS/kubeconfig aliases.
///
/// An alias ties one split AWS config (`~/.aws/conf.d/<alias>.conf`) to one
/// split kubeconfig (`~/.kube/conf.d/<alias>.yaml`). Add credential profiles
/// with `knife profile add`.
#[derive(Debug, Args)]
pub struct AliasCommand {
    #[command(subcommand)]
    pub command: AliasSubCommand,
}

#[derive(Debug, Subcommand)]
pub enum AliasSubCommand {
    /// List registered aliases.
    #[command(name = "ls", alias = "list")]
    Ls(Ls),
}

#[derive(Debug, Args)]
pub struct Ls {
    /// Emit JSON instead of a table.
    #[arg(long)]
    pub json: bool,
}
