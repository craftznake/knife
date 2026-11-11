use clap::{Args, Subcommand};

/// Inspect and add AWS profiles across aliases.
#[derive(Debug, Args)]
pub struct ProfileCommand {
    #[command(subcommand)]
    pub command: Option<ProfileSubCommand>,
}

#[derive(Debug, Subcommand)]
pub enum ProfileSubCommand {
    /// List profiles with their role, alias and account.
    #[command(name = "ls", alias = "list")]
    Ls(Ls),
    /// Add a profile by running `aws configure sso` against an alias config.
    #[command(name = "add")]
    Add(Add),
}

#[derive(Debug, Args)]
pub struct Ls {
    /// Only show profiles in this alias.
    #[arg(long, value_name = "ALIAS")]
    pub alias: Option<String>,
    /// Emit JSON instead of a table.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct Add {
    /// Alias to add the profile to; a name that does not exist yet is created.
    /// Omit to pick an alias (or create one) interactively.
    #[arg(long, value_name = "ALIAS")]
    pub alias: Option<String>,
    /// Profile name passed to `aws configure sso` (otherwise it prompts).
    #[arg(long, value_name = "PROFILE")]
    pub profile: Option<String>,
}

impl Ls {
    pub fn all() -> Self {
        Self {
            alias: None,
            json: false,
        }
    }
}
