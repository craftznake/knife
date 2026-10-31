use clap::{Args, Subcommand};

/// Inspect knife-pinned AWS sessions.
///
/// A "session" is a shell spawned by `knife aws login` with an alias'
/// AWS config, profile, region and kubeconfig pinned. Plain sessions live in
/// the pane that started them. Sessions started with `--hc` are backed by a
/// herdr-core terminal and can be reattached from another pane with
/// `knife session switch`.
#[derive(Debug, Args)]
pub struct SessionCommand {
    #[command(subcommand)]
    pub command: SessionSubCommand,
}

#[derive(Debug, Subcommand)]
pub enum SessionSubCommand {
    /// List live knife-pinned AWS sessions.
    #[command(name = "ls", alias = "list")]
    Ls(Ls),
    /// Attach to a live hc-backed session (fuzzy picker when omitted).
    #[command(name = "switch", alias = "attach")]
    Switch(Switch),
}

#[derive(Debug, Args)]
pub struct Ls {
    /// Emit JSON instead of a table.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct Switch {
    /// Session id, alias, profile, or hc address/name.
    pub target: Option<String>,
}
