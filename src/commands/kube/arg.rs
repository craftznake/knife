use clap::{Args, Subcommand};
use std::path::PathBuf;

/// Work with the kubeconfig pinned in this shell.
#[derive(Debug, Args)]
pub struct KubeCommand {
    /// Kubeconfig to operate on (defaults to $KUBECONFIG or the active alias).
    #[arg(long, global = true, value_name = "PATH")]
    pub kubeconfig: Option<PathBuf>,
    #[command(subcommand)]
    pub command: KubeSubCommand,
}

#[derive(Debug, Subcommand)]
pub enum KubeSubCommand {
    /// List contexts in the active kubeconfig.
    #[command(name = "ls", alias = "list")]
    Ls(Ls),
    /// Show the current context and namespace.
    #[command(name = "current", alias = "cur")]
    Current(Current),
    /// Switch the active kubeconfig to a context.
    #[command(name = "use", alias = "switch")]
    Use(Use),
    /// Set the namespace on the current context.
    #[command(name = "ns", alias = "namespace")]
    Ns(Ns),
}

#[derive(Debug, Args)]
pub struct Ls {
    /// Emit JSON instead of a table.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct Current {
    /// Emit JSON instead of text.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct Use {
    /// Context name to switch to.
    pub context: String,
}

#[derive(Debug, Args)]
pub struct Ns {
    /// Namespace to set on the current context.
    pub namespace: String,
}
