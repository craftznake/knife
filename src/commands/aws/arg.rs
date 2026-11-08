use crate::commands::aws::{
    asg::arg::AwsAsgCommand, console::arg::AwsConsoleCommand, ec2::arg::AwsEc2Command,
    eks::arg::AwsEksCommand, elb::arg::AwsElbCommand, route53::arg::AwsRoute53Command,
    ssm::arg::AwsSsmCommand, whoami::arg::AwsWhoAmICommand,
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

/// AWS services. Each one owns the actions it supports.
#[derive(Debug, Subcommand)]
#[command(rename_all = "kebab-case")]
pub enum AwsSubCommand {
    /// EC2 instances.
    Ec2(AwsEc2Command),
    /// Elastic Load Balancing.
    Elb(AwsElbCommand),
    /// Auto Scaling groups.
    Asg(AwsAsgCommand),
    /// Route 53 DNS records.
    Route53(AwsRoute53Command),
    /// EKS clusters.
    Eks(AwsEksCommand),
    /// Systems Manager sessions.
    Ssm(AwsSsmCommand),
    /// Describe the currently authenticated user.
    Whoami(AwsWhoAmICommand),
    /// Open the AWS web console.
    Console(AwsConsoleCommand),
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
