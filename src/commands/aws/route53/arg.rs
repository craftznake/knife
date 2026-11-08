use clap::{Args, Subcommand};

/// Operate on Route 53 resources.
#[derive(Debug, Args)]
pub struct AwsRoute53Command {
    #[command(subcommand)]
    pub command: Route53Action,
}

/// Route 53 operations.
#[derive(Debug, Subcommand)]
pub enum Route53Action {
    /// Get DNS records for a domain.
    Get(Route53Get),
}

/// Get records for a Route 53 domain.
#[derive(Debug, Args)]
pub struct Route53Get {
    /// Domain name to look up.
    #[arg(value_name = "DOMAIN", add = crate::recents::completer("route53"))]
    pub domain: String,
}
