use crate::{
    commands::{
        AliasCommand, AwsCommand, Base64Command, EchoCommand, JwtCommand, KubeCommand,
        LoginCommand, LogoutCommand, ProfileCommand, SessionCommand, prompt::PromptCommand,
    },
    error::{KnifeError, Result},
    shells::Shell,
};
use clap::{Args, CommandFactory, Parser, Subcommand};
use clap_complete::generate;

#[derive(Debug, Parser)]
#[clap(author, version, about)]
pub struct KnifeArgs {
    #[command(subcommand)]
    pub command: Command,

    /// Increase log detail (-v debug, -vv trace). Also: KNIFE_LOG=knife=debug
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    pub verbose: u8,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Echo command - starts echo services
    Echo(EchoCommand),
    /// JWT command - works with JWT
    Jwt(JwtCommand),
    /// Base64 command - works with base64
    Base64(Base64Command),
    /// AWS command - works with aws components
    Aws(AwsCommand),
    /// Alias command - inspect and register AWS/kubeconfig aliases
    Alias(AliasCommand),
    /// Kube command - inspect and switch the active kubeconfig context
    Kube(KubeCommand),
    /// Profile command - list AWS profiles and their account/role
    Profile(ProfileCommand),
    /// Session command - inspect knife-pinned AWS sessions
    Session(SessionCommand),
    /// Log in with an AWS SSO profile and pin it (plus its kube context) to a shell
    Login(LoginCommand),
    /// Log out of the current AWS SSO session
    Logout(LogoutCommand),
    /// Generate prompt value.
    Prompt(PromptCommand),
    /// Generate shell completion scripts.
    Completion(CompletionCommand),
}

#[derive(Debug, Args)]
pub struct CompletionCommand {
    #[arg(value_enum)]
    shell: Option<Shell>,
}

impl CompletionCommand {
    pub fn execute(&self) -> Result<()> {
        let user_shell = if let Some(shell) = self.shell {
            shell
        } else {
            // Auto-detect from SHELL environment variable
            tracing::debug!("shell not inputed, try to get from env");
            self.detect_shell()?
        };

        let mut cmd = KnifeArgs::command();
        let shell = match user_shell {
            Shell::Bash => clap_complete::Shell::Bash,
            Shell::Zsh => clap_complete::Shell::Zsh,
            Shell::Fish => clap_complete::Shell::Fish,
        };
        tracing::debug!("try to generate completion scripts for {shell}");

        let exe = std::env::current_exe()?;
        clap_complete::CompleteEnv::with_factory(KnifeArgs::command)
            .bin("knife")
            .completer(exe.to_string_lossy())
            .complete();
        generate(shell, &mut cmd, "knife", &mut std::io::stdout());
        Ok(())
    }

    fn detect_shell(&self) -> Result<Shell> {
        let shell_path = match std::env::var("SHELL") {
            Ok(path) => path,
            Err(_) => {
                return Err(KnifeError::NotFound {
                    kind: "ENV variable",
                    hint: Some("age: knife completion [bash|zsh|fish]"),
                    name: "SHELL".to_string(),
                });
            }
        };

        let shell_name = shell_path.rsplit('/').next().unwrap_or(&shell_path);

        let shell = match shell_name {
            "zsh" => Shell::Zsh,
            "bash" => Shell::Bash,
            "fish" => Shell::Fish,
            _ => {
                eprintln!("Unsupported shell: {}", shell_name);
                eprintln!("Supported shells: bash, zsh, fish");
                eprintln!("Usage: knife completion [bash|zsh|fish]");
                return Err(KnifeError::InvalidInput(format!(
                    "Unsupported shell: {}",
                    shell_name
                )));
            }
        };
        Ok(shell)
    }
}

#[cfg(test)]
mod tests {
    use super::KnifeArgs;
    use clap::CommandFactory;
    #[test]
    fn completion_help_has_current_syntax_without_stale_terms() {
        let help = KnifeArgs::command().render_long_help().to_string();

        assert!(!help.contains("activate"));
        assert!(!help.contains("--shell"));
        assert!(!help.contains("balacner"));
        assert!(!help.contains("seperated"));
    }

    #[test]
    fn completion_usage_has_current_command_name() {
        let mut command = KnifeArgs::command();
        command.build(); // propagates global args (-v) into subcommands
        let completion = command.find_subcommand_mut("completion").unwrap();
        let rendered = completion.render_usage().to_string();
        let help = completion.render_long_help().to_string();

        assert!(rendered.contains("[SHELL]"));
        assert!(help.contains("-v"));
        assert!(!rendered.contains("activate"));
        assert!(!rendered.contains("--shell"));
    }
}

#[test]
fn cli_is_valid() {
    KnifeArgs::command().debug_assert();
}

#[test]
fn help_snapshots() {
    fn walk(cmd: &mut clap::Command, path: String, out: &mut String) {
        out.push_str(&format!("===== {path}\n{}\n", cmd.render_long_help()));
        for sub in cmd.get_subcommands_mut() {
            let p = format!("{path} {}", sub.get_name());
            walk(sub, p, out);
        }
    }
    let mut out = String::new();
    walk(&mut KnifeArgs::command(), "knife".into(), &mut out);
    insta::assert_snapshot!(out);
}
