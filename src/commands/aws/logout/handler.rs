use std::process::Command;

use crate::commands::Output;
use crate::commands::aws::arg::GlobalOptions;
use crate::commands::aws::logout::arg::AWSLogoutCommand;

impl AWSLogoutCommand {
    pub async fn execute(self, opts: GlobalOptions) -> Result<Output, Box<dyn std::error::Error>> {
        let output = Output::new(opts.verbose);

        // Perform SSO logout
        match sso_logout(self.profile.as_deref()).await {
            Ok(_) => {
                output.stderr("SSO logout completed successfully");
                Ok(output)
            }
            Err(e) => {
                output.stderr(&format!("SSO logout failed: {}", e));
                Err(e)
            }
        }
    }
}

async fn sso_logout(profile: Option<&str>) -> Result<(), Box<dyn std::error::Error>> {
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
