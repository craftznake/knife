use clap::{Args, Subcommand};

/// Operate on EKS resources.
#[derive(Debug, Args)]
pub struct AwsEksCommand {
    /// EKS operation to execute.
    #[command(subcommand)]
    pub command: EksSubCommand,
}

/// EKS operations.
#[derive(Debug, Subcommand)]
#[command(rename_all = "kebab-case")]
pub enum EksSubCommand {
    /// Read an EKS resource.
    #[command(name = "get")]
    Get(EksGetCommand),
}

/// EKS read operations.
#[derive(Debug, Args)]
pub struct EksGetCommand {
    /// EKS resource to read.
    #[command(subcommand)]
    pub resource: EksGetResource,
}

/// EKS resources that can be listed.
#[derive(Debug, Subcommand)]
#[command(rename_all = "kebab-case")]
pub enum EksGetResource {
    /// List EKS cluster names.
    #[command(name = "clusters", alias = "cluster")]
    Clusters(ClustersArg),
}

#[derive(Debug, Args)]
pub struct ClustersArg {}
