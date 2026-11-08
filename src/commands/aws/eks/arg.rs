use clap::{Args, Subcommand};

/// Operate on EKS resources.
#[derive(Debug, Args)]
pub struct AwsEksCommand {
    #[command(subcommand)]
    pub command: EksAction,
}

/// EKS operations.
#[derive(Debug, Subcommand)]
pub enum EksAction {
    /// List EKS cluster names.
    Clusters,
}
