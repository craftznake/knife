use clap::Args;

#[derive(Debug, Args, Default)]
pub struct AwsLoginCommand {
    /// Alias whose split AWS config and kubeconfig should be pinned (e.g. grab-stg).
    #[arg(long, short = 'a', value_name = "ALIAS")]
    pub alias: Option<String>,
    /// Alias as a positional argument (e.g. `knife aws login grab-stg`).
    #[arg(value_name = "ALIAS", conflicts_with = "alias")]
    pub alias_positional: Option<String>,
    /// Profile name inside the alias config (if not provided, shows selection)
    #[arg(long)]
    pub profile: Option<String>,
    /// Kubernetes context to pin from the alias kubeconfig
    #[arg(long, value_name = "CONTEXT")]
    pub context: Option<String>,
    /// Print the pinned environment as JSON instead of spawning a shell
    #[arg(long)]
    pub no_shell: bool,
    /// Shell to spawn (defaults to $SHELL)
    #[arg(long, value_name = "PATH")]
    pub shell: Option<String>,
    /// Run the pinned shell in a persistent hc terminal and attach to it
    #[arg(long, conflicts_with = "no_shell")]
    pub hc: bool,
}
