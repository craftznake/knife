use crate::commands::aws::{
    asg::arg::AwsAsgCommand,
    console::arg::AwsConsoleCommand,
    eks::arg::AwsEksCommand,
    elb::arg::AwsElbCommand,
    login::arg::AwsLoginCommand,
    logout::arg::AwsLogoutCommand,
    resource::arg::{
        AttachResource, DeleteResource, DescribeResource, DetachResource, GetResource,
        ScaleResource,
    },
    route53::arg::AwsRoute53Command,
    ssm::arg::AwsSsmCommand,
    whoami::arg::AwsWhoAmICommand,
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
        default_value = "json"
    )]
    pub output_format: OutputFormat,
    /// AWS region context for AWS service operations.
    #[arg(long, short = 'r', global = true)]
    pub region: Option<String>,
    /// AWS profile used for authentication.
    #[arg(long, short = 'p', global = true)]
    pub profile: Option<String>,
    /// AWS operation to execute.
    #[command(subcommand)]
    pub command: AwsSubCommand,
    // #[arg(skip)]
    // pub handler_command: Option<(AwsHandlerCommand, OutputFormat)>,
}

/// AWS top-level operations.
#[derive(Debug, Subcommand)]
#[command(rename_all = "kebab-case")]
pub enum AwsSubCommand {
    /// Read an AWS resource.
    #[command(name = "get")]
    Get(GetResource),

    /// Describe an AWS resource.
    #[command(name = "describe")]
    Describe(DescribeResource),

    /// Delete an AWS resource.
    #[command(name = "delete")]
    Delete(DeleteResource),

    /// Scale an Auto Scaling group.
    #[command(name = "scale")]
    Scale(ScaleResource),

    /// Attach instances to an Auto Scaling group.
    #[command(name = "attach")]
    Attach(AttachResource),

    /// Detach instances from an Auto Scaling group.
    #[command(name = "detach")]
    Detach(DetachResource),

    /// Work with EKS resources.
    #[command(name = "eks")]
    Eks(AwsEksCommand),

    /// Describe the currently authenticated user.
    #[command(name = "whoami")]
    Whoami(AwsWhoAmICommand),

    /// Start an AWS Systems Manager session.
    #[command(name = "ssm")]
    Ssm(AwsSsmCommand),

    /// Log in to AWS with an SSO profile.
    #[command(name = "login")]
    Login(AwsLoginCommand),

    /// Log out of the current SSO session.
    #[command(name = "logout")]
    Logout(AwsLogoutCommand),

    /// Open the AWS web console.
    #[command(name = "console")]
    Console(AwsConsoleCommand),
}
/// Internal AWS command dispatched to a service handler.
#[derive(Debug)]
pub enum AwsHandlerCommand {
    Elb(AwsElbCommand),
    Route53(AwsRoute53Command),
    Asg(AwsAsgCommand),
    Eks(AwsEksCommand),
    Whoami(AwsWhoAmICommand),
    Ssm(AwsSsmCommand),
    Login(AwsLoginCommand),
    Logout(AwsLogoutCommand),
    Console(AwsConsoleCommand),
}

// impl From<AwsSubCommand> for AwsHandlerCommand {
//     fn from(value: AwsSubCommand) -> Self {
//         match value {
//             AwsSubCommand::Get(_)
//             | AwsSubCommand::Describe(_)
//             | AwsSubCommand::Delete(_)
//             | AwsSubCommand::Scale(_)
//             | AwsSubCommand::Attach(_)
//             | AwsSubCommand::Detach(_) => {
//                 unreachable!("resource commands are converted before dispatch")
//             }
//             AwsSubCommand::Eks(v) => Self::Eks(v),
//             AwsSubCommand::Whoami(v) => Self::Whoami(v),
//             AwsSubCommand::Ssm(v) => Self::Ssm(v),
//             AwsSubCommand::Login(v) => Self::Login(v),
//             AwsSubCommand::Logout(v) => Self::Logout(v),
//             AwsSubCommand::Console(v) => Self::Console(v),
//         }
//     }
// }
// impl TryFrom<AwsSubCommand> for AwsHandlerCommand {
//     type Error = KnifeError;
//     fn try_from(sub: AwsSubCommand) -> Result<Self> {
//         Ok(match sub {
//             AwsSubCommand::Get(g) => match g.resource {
//                 GetKind::Ec2(a)         => Self::Ec2(AwsEC2Command { command: EC2SubCommand::Get(SearchArg::try_from(a)?) }),
//                 GetKind::Elb(a)         => Self::Elb(AwsElbCommand { command: ElbSubCommand::Get(a.into()) }),
//                 GetKind::ElbListener(a) => Self::Elb(AwsElbCommand { command: ElbSubCommand::GetListeners(a.into()) }),
//                 GetKind::ElbRule(a)     => Self::Elb(AwsElbCommand { command: ElbSubCommand::GetRules(a.into()) }),
//                 GetKind::Asg(a)         => Self::Asg(AwsAsgCommand { name: a.name, command: AsgSubCommand::Get }),
//                 GetKind::Route53(a)     => Self::Route53(AwsRoute53Command { command: Route53SubCommand::Get { domain: a.domain } }),
//             },
//             AwsSubCommand::Describe(d) => match d.resource { DescribeKind::Ec2(a) =>  },
//             AwsSubCommand::Delete(d)   => match d.resource { DeleteKind::Ec2(a) => /* … */ },
//             AwsSubCommand::Scale(s)    => match s.resource { ScaleKind::Asg(a) => /* … */ },
//             AwsSubCommand::Attach(x)   => match x.resource { AttachKind::Asg(a) => /* … */ },
//             AwsSubCommand::Detach(x)   => match x.resource { DetachKind::Asg(a) => /* … */ },
//             AwsSubCommand::Eks(v)     => Self::Eks(v),
//             AwsSubCommand::Whoami(v)  => Self::Whoami(v),
//             AwsSubCommand::Ssm(v)     => Self::Ssm(v),
//             AwsSubCommand::Logout(v)  => Self::Logout(v),
//             AwsSubCommand::Console(v) => Self::Console(v),
//             AwsSubCommand::Login(v)   => Self::Login(v),
//         })
//     }
// }

#[derive(Debug)]
pub struct GlobalOptions {
    pub sdk_config: SdkConfig,
    pub output_format: OutputFormat,
}

impl GlobalOptions {
    /// `-o wide`: long resource view instead of the short one.
    pub fn wide(&self) -> bool {
        self.output_format == OutputFormat::Wide
    }
}
/// Output encoding used for AWS resource responses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "lowercase")]
pub enum OutputFormat {
    #[default]
    Json,
    Yaml,
    Table,
    Wide,
}
