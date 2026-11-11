use aws_sdk_ssm::Client;
use nix::sys::signal::{SigHandler, Signal, kill, signal as nix_signal};
use nix::unistd::Pid;
use serde_json::json;
use std::process::{Command, Stdio};
use tokio::signal::unix::{SignalKind, signal as tokio_signal};

use crate::commands::aws::error::aws_err;
use crate::commands::aws::{
    arg::GlobalOptions,
    ssm::arg::{SsmCommand, SsmSubCommand, StartArg},
};

impl SsmCommand {
    pub async fn execute(self, opts: &GlobalOptions) -> crate::error::Result<()> {
        let client = Client::new(&opts.sdk_config);
        match self.command {
            SsmSubCommand::Start(args) => args.execute(&client, opts).await,
        }
    }
}

impl StartArg {
    async fn execute(self, client: &Client, opts: &GlobalOptions) -> crate::error::Result<()> {
        let instance_id = &self.id;
        if instance_id.is_empty() {
            return Err("Error: Invalid instance ARN.".into());
        }

        // Check if session-manager-plugin is installed
        if !is_plugin_installed() {
            return Err("Error: session-manager-plugin is not installed.".into());
        }

        // Start the session
        let response = client
            .start_session()
            .set_target(Some(instance_id.to_string()))
            .send()
            .await
            .map_err(aws_err("start SSM session"))?;
        let session_id = response.session_id().unwrap_or_default();
        let token_value = response.token_value().unwrap_or_default();
        let stream_url = response.stream_url().unwrap_or_default();

        // Prepare parameters for session-manager-plugin
        let session_params = json!({
            "SessionId": session_id,
            "TokenValue": token_value,
            "StreamUrl": stream_url,
        });

        let start_session_params = json!({
            "Target": instance_id,
        });

        // Get region from SDK config
        let region = opts
            .sdk_config
            .region()
            .map(|r| r.as_ref())
            .unwrap_or("us-east-1");

        // Invoke session-manager-plugin
        let mut command = Command::new("session-manager-plugin");
        command
            .arg(session_params.to_string())
            .arg(region)
            .arg("StartSession")
            .arg("knife") // profile name (can be any identifier)
            .arg(start_session_params.to_string())
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());

        // Start the session-manager-plugin process
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => {
                return Err(format!("Failed to start interactive session: {}", e).into());
            }
        };

        // SIGTERM/SIGHUP may be sent directly to knife's pid only, not to the
        // whole pg, so forward them to our child explicitly.
        let mut sigterm = tokio_signal(SignalKind::terminate())?;
        let mut sighup = tokio_signal(SignalKind::hangup())?;

        // The child inherits knife's process group, by default, all processes in the same
        // pg receive the same set of signals delivered from terminal
        // At this point, we ignore all possible terminate signal so knife is not exited before ssm.

        // SAFETY: SigIgn installs no Rust handler; the previous dispositions are restored below.
        let old_int = unsafe { nix_signal(Signal::SIGINT, SigHandler::SigIgn) }?; // ctrl+c
        let old_quit = unsafe { nix_signal(Signal::SIGQUIT, SigHandler::SigIgn) }?; // ctrl+\
        let old_tstp = unsafe { nix_signal(Signal::SIGTSTP, SigHandler::SigIgn) }?; // ctrl+z
        let old_cont = unsafe { nix_signal(Signal::SIGCONT, SigHandler::SigIgn) }?; // fg

        let child_pid = Pid::from_raw(child.id() as i32);
        let sig_task = tokio::spawn(async move {
            tokio::select! {
                _ = sigterm.recv() => {
                    let _ = kill(child_pid, Signal::SIGTERM);
                }
                _ = sighup.recv() => {
                    let _ = kill(child_pid, Signal::SIGHUP);
                }
            }
        });

        let result = child.wait();

        // clean our background sig task
        sig_task.abort();

        // recover the signal handling of knife
        // SAFETY: SigIgn and restoring a previous disposition install no Rust handler.
        unsafe {
            let _ = nix_signal(Signal::SIGINT, old_int);
            let _ = nix_signal(Signal::SIGQUIT, old_quit);
            let _ = nix_signal(Signal::SIGTSTP, old_tstp);
            let _ = nix_signal(Signal::SIGCONT, old_cont);
        }

        // Wait for the child process to complete
        let exit_status = result?;
        if !exit_status.success() {
            return Err(format!("Session ended with code: {}", exit_status).into());
        }
        eprintln!("Session ended");
        Ok(())
    }
}

/// Check if session-manager-plugin is installed
fn is_plugin_installed() -> bool {
    Command::new("which")
        .arg("session-manager-plugin")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}
