use std::io::IsTerminal;

use clap::Args;

use crate::aws_profiles::{SsoProfile, get_sso_profiles};
use crate::commands::picker;
use crate::error::{KnifeError, Result};

/// Open the AWS web console for an SSO profile.
#[derive(Debug, Args)]
pub struct ConsoleCommand {
    /// Profile name (if not provided, uses AWS_PROFILE or asks you to pick one)
    #[arg(long)]
    pub select: bool,
}

pub fn run(arg: &ConsoleCommand) -> Result<()> {
    if !std::io::stdin().is_terminal() {
        return Err("stdin is not a TTY".into());
    };

    let profiles = get_sso_profiles()?;
    let sso_profile = match arg.select {
        true => select_profile(&profiles)?,
        false => {
            let name = std::env::var("AWS_PROFILE").map_err(|_| KnifeError::NotFound {
                    kind: "env",
                    name: "AWS_PROFILE".to_string(),
                    hint: Some("AWS_PROFILE is not set, either select using --select or put set the AWS_PROFILE"),
                })?;
            // // Same resolution as the rest of knife: --profile, then the profile
            // // pinned by `knife login` in this shell.
            profiles
                .iter()
                .find(|sso_profile| sso_profile.name == name)
                .ok_or(format!("failed to get sso_profile {name}"))?
        }
    };

    let _ = open::that(format!(
        "{}#/console?account_id={}&role_name={}",
        sso_profile.start_url, sso_profile.account_id, sso_profile.role_name
    ));
    Ok(())
}

fn select_profile(profiles: &[SsoProfile]) -> Result<&SsoProfile> {
    if profiles.is_empty() {
        eprintln!("No AWS SSO profiles found in ~/.aws/config");
        return Err("Error: No AWS SSO profiles found in ~/.aws/config".into());
    }

    // Interactive selection
    let profile_names: Vec<&str> = profiles.iter().map(|f| f.name.as_str()).collect();
    match picker::pick("Select AWS SSO profile", &profile_names, 0)? {
        Some(idx) => Ok(&profiles[idx]),
        None => Err(KnifeError::Cancelled),
    }
}
