use clap::{Args, Subcommand, ValueEnum};
use std::path::PathBuf;

/// Work with the kubeconfig pinned in this shell.
#[derive(Debug, Args)]
#[command(subcommand_precedence_over_arg = true)]
pub struct KubeCommand {
    /// Kubeconfig to operate on (defaults to $KUBECONFIG or the active alias).
    #[arg(long, global = true, value_name = "PATH")]
    pub kubeconfig: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Option<KubeSubCommand>,
    /// Context to switch to (shortcut for `kube use`).
    #[arg(value_name = "CONTEXT", add = crate::kubeconfig::completer())]
    pub context: Option<String>,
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
    /// Output format: short names, full context names, or JSON.
    #[arg(short = 'o', long = "output", value_enum, default_value = "short")]
    pub format: KubeListFormat,
    /// Emit JSON instead of a table (alias for `-o json`).
    #[arg(long)]
    pub json: bool,
    /// Include contexts from other AWS accounts in this kubeconfig.
    #[arg(long)]
    pub all: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "lowercase")]
pub enum KubeListFormat {
    /// Show the last component of each context, e.g. `stg-gt-mesh-eks-007`.
    #[default]
    Short,
    /// Show the full context, e.g. the EKS ARN.
    Wide,
    /// Emit the full context list as JSON.
    Json,
}

#[derive(Debug, Args)]
pub struct Current {
    /// Emit JSON instead of text.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct Use {
    /// Context name to switch to (short name or full context). Omit for a picker.
    #[arg(value_name = "CONTEXT", add = crate::kubeconfig::completer())]
    pub context: Option<String>,
}

#[derive(Debug, Args)]
pub struct Ns {
    /// Namespace to set on the current context.
    pub namespace: String,
}
