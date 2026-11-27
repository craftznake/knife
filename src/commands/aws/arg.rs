use crate::commands::aws::{
    asg::arg::AsgCommand, console::ConsoleCommand, ec2::arg::Ec2Command, eks::EksCommand,
    elb::arg::ElbCommand, route53::arg::Route53Command, ssm::arg::SsmCommand,
};
use aws_config::SdkConfig;
use clap::{Args, Subcommand, ValueEnum};

#[derive(Debug, Args)]
pub struct AwsCommand {
    /// Output format for AWS resource operations.
    #[arg(
        long = "output",
        short = 'o',
        value_enum,
        global = true,
        default_value = "table"
    )]
    pub output_format: OutputFormat,
    /// AWS region context for AWS service operations.
    #[arg(long, short = 'r', global = true)]
    pub region: Option<String>,
    /// AWS profile used for authentication.
    #[arg(long, short = 'p', global = true)]
    pub profile: Option<String>,
    /// AWS service to operate on.
    #[command(subcommand)]
    pub command: AwsSubCommand,
}

/// AWS services and utilities.
#[derive(Debug, Subcommand)]
#[command(rename_all = "kebab-case")]
pub enum AwsSubCommand {
    /// AWS services that require SDK configuration.
    #[command(flatten)]
    SdkConfigured(ConfiguredCommand),

    /// AWS services that doesn't require SDK configuration.
    #[command(flatten)]
    SdkNonConfigured(NonConfiguredCommand),
}

#[derive(Debug, Subcommand)]
#[command(rename_all = "kebab-case")]
pub enum ConfiguredCommand {
    /// EC2 instances.
    Ec2(Ec2Command),
    /// Elastic Load Balancing.
    Elb(ElbCommand),
    /// Auto Scaling groups.
    Asg(AsgCommand),
    /// Route 53 DNS records.
    Route53(Route53Command),
    /// EKS clusters.
    Eks(EksCommand),
    /// Systems Manager sessions.
    Ssm(SsmCommand),
    /// Describe the currently authenticated user.
    Whoami,
}

#[derive(Debug, Subcommand)]
#[command(rename_all = "kebab-case")]
pub enum NonConfiguredCommand {
    /// Open the AWS web console.
    Console(ConsoleCommand),
}

#[derive(Debug)]
pub struct GlobalOptions {
    pub sdk_config: SdkConfig,
    pub output_format: OutputFormat,
}

impl GlobalOptions {
    /// Build the full (`long()`) view of a resource?
    ///
    /// Machine formats (`json`, `yaml`) and `wide` are complete; only the
    /// default `table` is trimmed to the short view. This is the one place
    /// that decides, so handlers must not look at `output_format` themselves.
    pub fn long(&self) -> bool {
        self.output_format != OutputFormat::Table
    }
}
/// Output encoding used for AWS resource responses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "lowercase")]
pub enum OutputFormat {
    /// A table with the default columns
    #[default]
    Table,
    /// A table with extra columns
    Wide,
    /// Every field, as JSON
    Json,
    /// Every field, as YAML
    Yaml,
}
