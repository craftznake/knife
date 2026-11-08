use clap::{Args, Subcommand};

/// Operate on Elastic Load Balancing resources.
#[derive(Debug, Args)]
pub struct AwsElbCommand {
    #[command(subcommand)]
    pub command: ElbAction,
}

/// Load balancer operations.
#[derive(Debug, Subcommand)]
pub enum ElbAction {
    /// Find load balancers by name.
    Get(ElbGet),
    /// List the listeners of a load balancer.
    Listeners(ElbListenerGet),
    /// List the rules of a listener.
    Rules(ElbRulesGet),
}

/// Get a load balancer by name.
#[derive(Debug, Args)]
pub struct ElbGet {
    /// Load balancer name to search for.
    #[arg(value_name = "NAME", add = crate::recents::completer("elb"))]
    pub name: Option<String>,
    /// Maximum number of results.
    #[arg(long)]
    pub limit: Option<i8>,
    /// Match the name exactly.
    #[arg(long)]
    pub exact: bool,
}

/// Get listeners for a load balancer.
#[derive(Debug, Args)]
pub struct ElbListenerGet {
    /// Load balancer ARN.
    #[arg(value_name = "LOAD-BALANCER-ARN", add = crate::recents::completer("elb-listeners"))]
    pub arn: String,
}

/// Get rules for a listener.
#[derive(Debug, Args)]
pub struct ElbRulesGet {
    /// Listener ARN.
    #[arg(value_name = "LISTENER-ARN", add = crate::recents::completer("elb-rules"))]
    pub arn: String,
    /// Filter rules with comma-separated KEY=VALUE selectors.
    #[arg(short='l',long="selector",value_delimiter=',',value_parser=parse_selector, num_args=1..)]
    pub selector: Vec<(String, String)>,
    /// Maximum number of results.
    #[arg(long)]
    pub limit: Option<i8>,
}

fn parse_selector(value: &str) -> Result<(String, String), String> {
    match value.split_once('=') {
        Some((key, val)) if !key.is_empty() && !val.is_empty() => {
            Ok((key.to_owned(), val.to_owned()))
        }
        _ => Err(format!("selector must be KEY=VALUE: {value}")),
    }
}
