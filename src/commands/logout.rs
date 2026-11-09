use std::process::Command;

use clap::Args;

#[derive(Debug, Args)]
pub struct LogoutCommand {
    /// Profile name (if not provided, will logout all profile)
    #[arg(long)]
    pub profile: Option<String>,
}

impl LogoutCommand {
    pub async fn execute(self) -> crate::error::Result<()> {
        // Perform SSO logout
        match sso_logout(self.profile.as_deref()).await {
            Ok(_) => {
                eprintln!("SSO logout completed successfully");
                Ok(())
            }
            Err(e) => {
                eprintln!("SSO logout failed: {}", e);
                Err(e)
            }
        }
    }
}

async fn sso_logout(profile: Option<&str>) -> crate::error::Result<()> {
    // Execute aws sso logout command
    let mut cmd = Command::new("aws");
    cmd.arg("sso").arg("logout");
    if let Some(p) = profile {
        cmd.arg("--profile").arg(p);
    };
    match cmd.status() {
        Ok(exit_status) => {
            if !exit_status.success() {
                return Err(format!("SSO logout failed with code: {}", exit_status).into());
            }
            Ok(())
        }
        Err(e) => Err(format!("Failed to logout SSO: {}", e).into()),
    }
}
