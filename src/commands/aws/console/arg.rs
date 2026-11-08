use clap::Args;

/// Open the AWS web console for an SSO profile.
#[derive(Debug, Args)]
pub struct AwsConsoleCommand {
    /// Profile name (if not provided, uses AWS_PROFILE or asks you to pick one)
    #[arg(long)]
    pub profile: Option<String>,
}
