use clap::Args;

#[derive(Debug, Args, Default)]
pub struct LoginCommand {
    /// Alias whose split AWS config and kubeconfig should be pinned (e.g. grab-stg).
    ///
    /// Only needed to scope the profile list; the alias is normally inferred
    /// from the profile's config file.
    #[arg(long, short = 'a', value_name = "ALIAS")]
    pub alias: Option<String>,
    /// Profile to log in with (e.g. grab-stg-mesh) or an alias name.
    ///
    /// The owning alias is inferred from the profile, so
    /// `knife login grab-stg-mesh` is enough.
    #[arg(
        value_name = "PROFILE",
        conflicts_with = "profile",
        add = crate::aws_profiles::target_completer()
    )]
    pub target: Option<String>,
    /// Profile name inside the alias config (if not provided, shows selection)
    #[arg(long, add = crate::aws_profiles::profile_completer())]
    pub profile: Option<String>,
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
