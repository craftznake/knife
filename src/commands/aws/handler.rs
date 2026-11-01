use aws_config::{BehaviorVersion, Region, SdkConfig};

use crate::commands::{
    AwsCommand, CommandHandler, Output,
    aws::arg::{AwsHandlerCommand, GlobalOptions},
};

pub struct AwsHandler {
    cmd: AwsCommand,
}

fn recent_target(
    command: &AwsCommand,
) -> (Option<String>, Option<&'static str>, Option<String>, bool) {
    use crate::commands::aws::{arg::AwsSubCommand, resource::arg::GetKind};
    let profile = command.profile.clone();
    let target = match &command.command {
        AwsSubCommand::Get(get) => match &get.resource {
            GetKind::Ec2(args) => args.identifier.as_deref().map(|id| ("ec2", id)),
            GetKind::Elb(args) => args.name.as_deref().map(|name| ("elb", name)),
            GetKind::ElbListener(args) => Some(("elb-listeners", args.arn.as_str())),
            GetKind::ElbRule(args) => Some(("elb-rules", args.arn.as_str())),
            GetKind::Asg(args) => Some(("asg", args.name.as_str())),
            GetKind::Route53(args) => Some(("route53", args.domain.as_str())),
        },
        AwsSubCommand::Scale(args) => match &args.resource {
            crate::commands::aws::resource::arg::ScaleKind::Asg(args) => {
                Some(("asg", args.name.as_str()))
            }
        },
        AwsSubCommand::Attach(args) => match &args.resource {
            crate::commands::aws::resource::arg::AttachKind::Asg(args) => {
                Some(("asg", args.name.as_str()))
            }
        },
        AwsSubCommand::Detach(args) => match &args.resource {
            crate::commands::aws::resource::arg::DetachKind::Asg(args) => {
                Some(("asg", args.name.as_str()))
            }
        },
        _ => None,
    };
    let is_read = matches!(
        &command.command,
        AwsSubCommand::Get(_)
            | AwsSubCommand::Scale(_)
            | AwsSubCommand::Attach(_)
            | AwsSubCommand::Detach(_)
    );
    match target {
        Some((resource, id)) => (profile, Some(resource), Some(id.to_string()), is_read),
        None => (profile, None, None, false),
    }
}

async fn account_id(config: &SdkConfig) -> Option<String> {
    aws_sdk_sts::Client::new(config)
        .get_caller_identity()
        .send()
        .await
        .ok()
        .and_then(|identity| identity.account().map(str::to_owned))
}

impl CommandHandler for AwsHandler {
    async fn execute(self) -> Result<Output, Box<dyn std::error::Error>> {
        let mut command_args = self.cmd;
        let (_requested_profile, resource, identifier, is_read) = recent_target(&command_args);
        command_args.normalize_resource()?;
        let handler_command = command_args.handler_command;
        let AwsCommand {
            command,
            region,
            profile,
            verbose,
            debug,
            output_format,
            ..
        } = command_args;

        // Some commands don't need to load AWS config, just execute them directly
        let output_format = handler_command
            .as_ref()
            .map_or(output_format, |(_, format)| *format);

        let command = handler_command
            .map(|(command, _)| command)
            .unwrap_or_else(|| command.into());

        if let AwsHandlerCommand::Login(login_cmd) = command {
            // SSO login doesn't require credentials; it may also `exec` a
            // pinned shell, in which case this never returns.
            return login_cmd.execute(verbose).await;
        }

        let selected_profile = profile.clone();
        let sdk_config = Self::load_sdk_config(region, selected_profile.clone(), verbose).await?;
        let opts = GlobalOptions {
            verbose: verbose || debug,
            sdk_config: sdk_config.clone(),
            output_format,
        };

        // Note: SSO command is handled above before credential loading
        let output = match command {
            AwsHandlerCommand::Elb(elb_cmd) => elb_cmd.execute(opts).await?,
            AwsHandlerCommand::Whoami(whoami_cmd) => whoami_cmd.execute(opts).await?,
            AwsHandlerCommand::Route53(route53_cmd) => route53_cmd.execute(opts).await?,
            AwsHandlerCommand::Ec2(ec2_cmd) => ec2_cmd.execute(opts).await?,
            AwsHandlerCommand::Asg(asg_cmd) => asg_cmd.execute(opts).await?,
            AwsHandlerCommand::Eks(eks_cmd) => eks_cmd.execute(opts).await?,
            AwsHandlerCommand::Ssm(ssm_cmd) => ssm_cmd.execute(opts).await?,
            AwsHandlerCommand::Console(console_cmd) => console_cmd.execute(opts).await?,
            AwsHandlerCommand::Logout(logout_cmd) => logout_cmd.execute(opts).await?,
            AwsHandlerCommand::Login(_) => {
                unreachable!("SSO command should have been handled earlier")
            }
        };
        if let (Some(resource), Some(identifier)) = (resource, identifier) {
            let active_profile = _requested_profile
                .or_else(|| profile.clone())
                .or_else(|| std::env::var("AWS_PROFILE").ok())
                .unwrap_or_else(|| "default".to_string());
            if is_read && let Some(account_id) = account_id(&sdk_config).await {
                crate::recents::record(&active_profile, &account_id, resource, &identifier);
            }
        }
        Ok(output)
    }
}

impl AwsHandler {
    pub fn new(cmd: AwsCommand) -> Self {
        AwsHandler { cmd }
    }

    async fn load_sdk_config(
        region: Option<String>,
        profile: Option<String>,
        verbose: bool,
    ) -> Result<SdkConfig, Box<dyn std::error::Error>> {
        // Start with AWS defaults (respects AWS_PROFILE, AWS_REGION, etc.)
        let mut config_loader = aws_config::defaults(BehaviorVersion::latest());
        // Profile selection priority:
        // 1. Explicit --profile flag
        // 2. AWS_PROFILE environment variable (set by `knife aws login`)
        // 3. AWS SDK default profile
        let selected_profile = if let Some(profile_name) = &profile {
            if verbose {
                eprintln!("Using profile from --profile flag: {}", profile_name);
            }
            Some(profile_name.clone())
        } else if let Ok(env_profile) = std::env::var("AWS_PROFILE") {
            if verbose {
                eprintln!("Using profile from AWS_PROFILE env: {}", env_profile);
            }
            Some(env_profile)
        } else {
            if verbose {
                eprintln!("No profile specified, using default AWS profile");
            }
            None
        };

        if let Some(profile_name) = selected_profile {
            config_loader = config_loader.profile_name(profile_name);
        }

        // Region selection priority:
        // 1. Explicit --region flag
        // 2. AWS_REGION environment variable (set by `knife aws login`)
        // 3. Profile's configured region (AWS SDK handles this)
        let selected_region = if let Some(region_str) = region {
            if verbose {
                eprintln!("Using region from --region flag: {}", region_str);
            }
            Some(region_str)
        } else if let Ok(env_region) = std::env::var("AWS_REGION") {
            if verbose {
                eprintln!("Using region from AWS_REGION env: {}", env_region);
            }
            Some(env_region)
        } else {
            if verbose {
                eprintln!("Using region from profile config");
            }
            None
        };

        if let Some(region_str) = selected_region {
            config_loader = config_loader.region(Region::new(region_str));
        }

        // Try to load the config - AWS SDK will validate profile exists
        let sdk_config = config_loader.load().await;

        // Verify credentials are available
        if sdk_config.credentials_provider().is_none() {
            return Err("No AWS credentials found\n\nPlease ensure:\n  1. Profile exists\n  2. AWS_PROFILE environment variable is set, or\n  3. Use --profile flag to specify a profile".into());
        }

        // Verify region is set
        if sdk_config.region().is_none() {
            return Err("Region not found\n\nPlease ensure:\n  1. Region is set in current profile\n  2. AWS_REGION environment variable is set, or\n  3. Use --region flag to specify a region".into());
        }
        Ok(sdk_config)
    }
}
