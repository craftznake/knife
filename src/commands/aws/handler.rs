use crate::{
    commands::{
        AwsCommand,
        aws::{
            arg::{AwsSubCommand, ConfiguredCommand, GlobalOptions, NonConfiguredCommand},
            asg::{self, arg::AsgAction},
            console,
            ec2::{self, arg::Ec2Action},
            eks,
            elb::{self, arg::ElbAction},
            route53::{self, arg::Route53Action},
            ssm, whoami,
        },
    },
    error::{KnifeError, Result},
};
use aws_config::{BehaviorVersion, Region, SdkConfig};

pub async fn run(cmd: AwsCommand) -> Result<()> {
    let AwsCommand {
        output_format,
        region,
        profile,
        command,
    } = cmd;

    match command {
        AwsSubCommand::SdkNonConfigured(command) => match command {
            NonConfiguredCommand::Console(c) => console::run(&c)?,
        },
        AwsSubCommand::SdkConfigured(command) => {
            let recent = recent_target(&command);
            let sdk_config = load_sdk_config(&region, &profile).await?;
            let opts = GlobalOptions {
                sdk_config: sdk_config.clone(),
                output_format,
            };
            match command {
                ConfiguredCommand::Ec2(c) => ec2::run(&c, &opts).await?,
                ConfiguredCommand::Elb(c) => elb::run(&c, &opts).await?,
                ConfiguredCommand::Asg(c) => asg::run(&c, &opts).await?,
                ConfiguredCommand::Route53(c) => route53::run(&c, &opts).await?,
                ConfiguredCommand::Eks(c) => eks::run(&c, &opts).await?,
                ConfiguredCommand::Ssm(c) => ssm::run(&c, &opts).await?,
                ConfiguredCommand::Whoami => whoami::run(&opts).await?,
            }
            if let Some((resource, identifier)) = recent {
                let active_profile = profile
                    .or_else(|| std::env::var("AWS_PROFILE").ok())
                    .unwrap_or_else(|| "default".to_string());
                if let Some(account_id) = account_id(&sdk_config).await {
                    crate::recents::record(&active_profile, &account_id, resource, &identifier);
                }
            }
        }
    }

    Ok(())
}

/// The resource a successful command looked at, remembered for completion.
fn recent_target(command: &ConfiguredCommand) -> Option<(&'static str, String)> {
    match command {
        ConfiguredCommand::Ec2(c) => match &c.command {
            Ec2Action::Get(a) => a.identifier.clone().map(|id| ("ec2", id)),
            Ec2Action::Describe(_) | Ec2Action::Terminate(_) => None,
        },
        ConfiguredCommand::Elb(c) => match &c.command {
            ElbAction::Get(a) => a.name.clone().map(|name| ("elb", name)),
            ElbAction::Listeners(a) => Some(("elb-listeners", a.arn.clone())),
            ElbAction::Rules(a) => Some(("elb-rules", a.arn.clone())),
        },
        ConfiguredCommand::Asg(c) => match &c.command {
            AsgAction::Get(a) => Some(("asg", a.name.clone())),
            AsgAction::Scale(a) => Some(("asg", a.name.clone())),
            AsgAction::Attach(a) => Some(("asg", a.name.clone())),
            AsgAction::Detach(a) => Some(("asg", a.name.clone())),
        },
        ConfiguredCommand::Route53(c) => match &c.command {
            Route53Action::Get(a) => Some(("route53", a.domain.clone())),
        },
        _ => None,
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

async fn load_sdk_config(region: &Option<String>, profile: &Option<String>) -> Result<SdkConfig> {
    // Start with AWS defaults (respects AWS_PROFILE, AWS_REGION, etc.)
    let mut config_loader = aws_config::defaults(BehaviorVersion::latest());
    // Profile selection priority:
    // 1. Explicit --profile flag
    // 2. AWS_PROFILE environment variable (set by `knife login`)
    // 3. AWS SDK default profile
    let selected_profile = if let Some(profile_name) = &profile {
        tracing::debug!("Using profile from --profile flag: {}", profile_name);
        Some(profile_name.clone())
    } else if let Ok(env_profile) = std::env::var("AWS_PROFILE") {
        tracing::debug!("Using profile from AWS_PROFILE env: {}", env_profile);

        Some(env_profile)
    } else {
        tracing::debug!("No profile specified, using default AWS profile");
        None
    };

    if let Some(profile_name) = selected_profile {
        config_loader = config_loader.profile_name(profile_name);
    }

    // Region selection priority:
    // 1. Explicit --region flag
    // 2. AWS_REGION environment variable (set by `knife login`)
    // 3. Profile's configured region (AWS SDK handles this)
    let selected_region = if let Some(region_str) = region {
        tracing::debug!("Using region from --region flag: {}", region_str);
        Some(region_str.to_string())
    } else if let Ok(env_region) = std::env::var("AWS_REGION") {
        tracing::debug!("Using region from AWS_REGION env: {}", env_region);
        Some(env_region)
    } else {
        tracing::debug!("Using region from profile config");
        None
    };

    if let Some(region_str) = selected_region {
        config_loader = config_loader.region(Region::new(region_str));
    }

    // Try to load the config - AWS SDK will validate profile exists
    let sdk_config = config_loader.load().await;

    if sdk_config.credentials_provider().is_none() {
        return Err(KnifeError::AwsConfig {
            missing: "credentials",
        });
    }
    if sdk_config.region().is_none() {
        return Err(KnifeError::AwsConfig { missing: "region" });
    }
    Ok(sdk_config)
}
