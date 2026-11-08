use clap::Args;

#[derive(Debug, Args)]
pub struct LogoutCommand {
    /// Profile name (if not provided, will logout all profile)
    #[arg(long)]
    pub profile: Option<String>,
}
