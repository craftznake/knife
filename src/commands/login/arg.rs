use clap::Args;

#[derive(Debug, Args, Default)]
pub struct LoginCommand {
    /// Profile to log in with (e.g. grab-stg-mesh).
    ///
    /// The owning alias is inferred from the profile, so
    /// `knife login grab-stg-mesh` is enough. Omit it to pick from every
    /// profile; unlike a picker, a name is matched exactly.
    #[arg(
        value_name = "PROFILE",
        add = crate::aws_profiles::profile_completer()
    )]
    pub target: Option<String>,
    /// Kubernetes context to pin from the alias kubeconfig
    #[arg(long, value_name = "CONTEXT")]
    pub context: Option<String>,
    /// Shell to spawn (defaults to $SHELL)
    #[arg(long, value_name = "PATH")]
    pub shell: Option<String>,
    /// Run the pinned shell in a persistent hc terminal and attach to it
    #[arg(long)]
    pub hc: bool,
}
