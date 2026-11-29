use clap::Args;

use crate::aws_profiles;
use crate::error::Result;

/// Open the AWS web console for an SSO profile.
#[derive(Debug, Args)]
pub struct ConsoleCommand {
    /// Ask which profile to open instead of using AWS_PROFILE
    #[arg(long)]
    pub select: bool,
}

pub fn run(arg: &ConsoleCommand) -> Result<()> {
    let name = if arg.select {
        None
    } else {
        std::env::var("AWS_PROFILE").ok()
    };
    let profile = aws_profiles::resolve_profile(name.as_deref())?;

    let (Some(start_url), Some(account), Some(role), Some(region)) = (
        profile.start_url.as_deref(),
        profile.account.as_deref(),
        profile.role.as_deref(),
        profile.region.as_deref(),
    ) else {
        return Err(format!(
            "'{}' needs sso_start_url, sso_account_id and sso_role_name to open the console",
            profile.name
        )
        .into());
    };

    let _ = open::that(format!(
        "{start_url}#/console?account_id={account}&role_name={role}&destination=https%3A%2F%2F{region}.console.aws.amazon.com%2Fconsole%2Fhome%3Fregion%3D{region}"
    ));
    Ok(())
}
