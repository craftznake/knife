use crate::error::KnifeError;
use clap::{Args, Subcommand};

/// Operate on EC2 instances.
#[derive(Debug, Args)]
pub struct Ec2Command {
    #[command(subcommand)]
    pub command: Ec2Action,
}

/// EC2 instance operations.
#[derive(Debug, Subcommand)]
pub enum Ec2Action {
    /// Find EC2 instances by identifier or filters.
    Get(Ec2Get),
    /// Describe one EC2 instance.
    Describe(Ec2Describe),
    /// Terminate an EC2 instance (stop, then terminate).
    Terminate(Ec2Terminate),
}

/// Validated EC2 search, built from [`Ec2Get`].
#[derive(Clone, Debug)]
pub struct SearchArg {
    pub private_ip: Option<String>,
    pub public_ip: Option<String>,
    pub instance_id: Option<String>,
    pub name: Option<String>,
    pub state: Vec<String>,
}

pub(crate) fn validate_ip_address(s: &str) -> Result<String, String> {
    // Simple IP validation
    if s.contains('.') && s.split('.').count() == 4 {
        // Check if all parts are valid numbers
        for part in s.split('.') {
            if part.parse::<u8>().is_ok() {
                // u8 is already 0-255, so no need to check > 255
            } else {
                return Err(format!("Invalid IP address: {} (non-numeric octet)", s));
            }
        }
        Ok(s.to_string())
    } else {
        Err(format!(
            "Invalid IP address format: {} (expected format: x.x.x.x)",
            s
        ))
    }
}

pub(crate) fn validate_name(s: &str) -> Result<String, String> {
    if s.is_empty() {
        Err("Instance name cannot be empty".to_string())
    } else if s.len() > 255 {
        Err("Instance name too long (max 255 characters)".to_string())
    } else {
        Ok(s.to_string())
    }
}

pub(crate) fn validate_state(s: &str) -> Result<String, String> {
    let valid_states = [
        "pending",
        "running",
        "shutting-down",
        "terminated",
        "stopping",
        "stopped",
    ];
    let state_lower = s.to_lowercase();

    if valid_states.contains(&state_lower.as_str()) {
        Ok(state_lower)
    } else {
        Err(format!(
            "Invalid instance state: '{}'. Valid states are: {}",
            s,
            valid_states.join(", ")
        ))
    }
}

/// Search EC2 instances by identifier or filters.
#[derive(Debug, Args)]
pub struct Ec2Get {
    /// Instance identifier; required unless a filter is supplied.
    #[arg(value_name = "IDENTIFIER", required_unless_present_any = ["selector", "state", "private_ip", "public_ip"], add = crate::recents::completer("ec2"), value_parser=validate_name)]
    pub identifier: Option<String>,
    /// Filter by comma-separated KEY=VALUE selectors.
    #[arg(long="selector", value_delimiter=',', value_parser=parse_selector, num_args=1..)]
    pub selector: Option<Vec<String>>,
    /// Filter by one or more instance states.
    #[arg(long, value_parser=validate_state, num_args=1..)]
    pub state: Vec<String>,
    /// Filter by private IP address.
    #[arg(long, value_parser=validate_ip_address)]
    pub private_ip: Option<String>,
    /// Filter by public IP address.
    #[arg(long, value_parser=validate_ip_address)]
    pub public_ip: Option<String>,
}

/// Describe an EC2 instance.
#[derive(Debug, Args)]
pub struct Ec2Describe {
    /// Instance ID.
    #[arg(value_name = "ID")]
    pub id: String,
}

/// Terminate an EC2 instance.
#[derive(Debug, Args)]
pub struct Ec2Terminate {
    /// Instance ID to terminate.
    #[arg(value_name = "ID")]
    pub id: String,
    /// Skip the confirmation prompt.
    #[arg(long)]
    pub yes: bool,
}

fn parse_selector(value: &str) -> Result<String, String> {
    let (key, val) = value
        .split_once('=')
        .ok_or_else(|| format!("selector must be KEY=VALUE: {value}"))?;
    if key.is_empty() || val.is_empty() {
        Err(format!("selector must be KEY=VALUE: {value}"))
    } else {
        Ok(value.to_owned())
    }
}

impl TryFrom<&Ec2Get> for SearchArg {
    type Error = KnifeError;

    fn try_from(args: &Ec2Get) -> Result<Self, KnifeError> {
        let invalid = |msg: String| KnifeError::InvalidInput(msg);
        if !args.state.is_empty() && (args.private_ip.is_some() || args.public_ip.is_some()) {
            return Err(invalid(
                "--state cannot be combined with --private-ip or --public-ip".into(),
            ));
        }

        let (mut name, mut instance_id) = (None, None);
        for pair in args.selector.iter().flatten() {
            let (key, value) = pair
                .split_once('=')
                .filter(|(_, value)| !value.is_empty())
                .ok_or_else(|| invalid(format!("selector must be KEY=VALUE: {pair}")))?;
            match key {
                "name" => name = Some(validate_name(value).map_err(invalid)?),
                "id" => instance_id = Some(value.to_owned()),
                _ => {
                    return Err(invalid(format!(
                        "unsupported EC2 selector key: {key} (supported: name, id)"
                    )));
                }
            }
        }

        // A bare identifier is an instance id when it looks like one, else a name.
        if let Some(identifier) = args.identifier.to_owned() {
            if identifier.starts_with("i-") {
                instance_id = instance_id.or(Some(identifier));
            } else {
                name = name.or(Some(identifier));
            }
        }

        let search = SearchArg {
            private_ip: args.private_ip.to_owned(),
            public_ip: args.public_ip.to_owned(),
            instance_id,
            name,
            state: args.state.to_owned(),
        };
        if search.name.is_none()
            && search.private_ip.is_none()
            && search.public_ip.is_none()
            && search.instance_id.is_none()
            && search.state.is_empty()
        {
            return Err(invalid(
                "At least one search parameter must be provided".into(),
            ));
        }
        Ok(search)
    }
}
