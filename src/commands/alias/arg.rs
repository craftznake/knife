use clap::{Args, Subcommand};

/// Inspect and register AWS/kubeconfig aliases.
///
/// An alias ties one split AWS config (`~/.aws/conf.d/<alias>.conf`) to one
/// split kubeconfig (`~/.kube/conf.d/<alias>.yaml`).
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
    /// Show one alias.
    #[command(name = "show")]
    Show(Show),
    /// Register a new alias by running `aws configure sso` against its split config.
    #[command(name = "add")]
    Add(Add),
}

#[derive(Debug, Args)]
pub struct Ls {
    /// Emit JSON instead of a table.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct Show {
    /// Alias name (for example `grab-stg`).
    pub name: String,
    /// Emit JSON instead of a table.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct Add {
    /// Alias name (for example `grab-stg`).
    pub name: String,
    /// Profile name passed to `aws configure sso` (otherwise it prompts).
    #[arg(long)]
    pub profile: Option<String>,
    /// Run `aws configure sso` even when the alias file already exists.
    #[arg(long)]
    pub force: bool,
}
