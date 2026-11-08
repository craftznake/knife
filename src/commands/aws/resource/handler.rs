// use super::{
//     super::{
//         arg::{AwsCommand, AwsHandlerCommand, AwsSubCommand, OutputFormat},
//         asg::arg::{
//             AsgSubCommand, AttachInstancesArg, AwsAsgCommand, DetachInstancesArg, ScaleArg,
//         },
//         ec2::arg::SearchArg,
//         elb::arg::{AwsElbCommand, ElbSubCommand, GetArg, GetListenersArg, GetRulesArg},
//         route53::arg::{AwsRoute53Command, Route53SubCommand},
//     },
//     arg::*,
// };

// impl AwsResourceCommand {
//     pub fn into_handler(
//         self,
//         output_format: OutputFormat,
//     ) -> Result<(AwsHandlerCommand, OutputFormat), String> {
//         let (command, format) = match self.into_verb() {
//             ResourceVerb::Get(get) => match get.resource {
//                 GetKind::Ec2(args) => {
//                     if !args.state.is_empty()
//                         && (args.private_ip.is_some() || args.public_ip.is_some())
//                     {
//                         return Err(
//                             "--state cannot be combined with --private-ip or --public-ip".into(),
//                         );
//                     }
//                     let selector = args.selector.unwrap_or_default();
//                     let (name, instance_id) =
//                         selector.iter().try_fold((None, None), |(name, id), pair| {
//                             let (key, value) = pair
//                                 .split_once('=')
//                                 .ok_or_else(|| format!("selector must be KEY=VALUE: {pair}"))?;
//                             if value.is_empty() {
//                                 return Err(format!("selector must be KEY=VALUE: {pair}"));
//                             }
//                             match key {
//                                 "name" => Ok((Some(value.to_owned()), id)),
//                                 "id" => Ok((name, Some(value.to_owned()))),
//                                 _ => Err(format!(
//                                     "unsupported EC2 selector key: {key} (supported: name, id)"
//                                 )),
//                             }
//                         })?;
//                     let identifier = args.identifier;
//                     let name = name.or_else(|| {
//                         identifier
//                             .as_ref()
//                             .filter(|s| !s.starts_with("i-"))
//                             .cloned()
//                     });
//                     let instance_id =
//                         instance_id.or_else(|| identifier.filter(|s| s.starts_with("i-")));
//                     let search = SearchArg {
//                         fuzzy: false,
//                         private_ip: args.private_ip,
//                         public_ip: args.public_ip,
//                         instance_id,
//                         name,
//                         state: args.state,
//                     };
//                     (
//                         AwsHandlerCommand::Ec2(AwsEC2Command {
//                             command: EC2SubCommand::Get(search.normalize()?),
//                         }),
//                         output_format,
//                     )
//                 }
//                 GetKind::Elb(args) => (
//                     AwsHandlerCommand::Elb(AwsElbCommand {
//                         command: ElbSubCommand::Get(GetArg {
//                             name: args.name.unwrap_or_default(),
//                             num: args.limit,
//                             fuzzy: !args.exact,
//                         }),
//                     }),
//                     output_format,
//                 ),
//                 GetKind::ElbListener(args) => (
//                     AwsHandlerCommand::Elb(AwsElbCommand {
//                         command: ElbSubCommand::GetListeners(GetListenersArg {
//                             loadbalancer_arn: args.arn,
//                         }),
//                     }),
//                     output_format,
//                 ),
//                 GetKind::ElbRule(args) => (
//                     AwsHandlerCommand::Elb(AwsElbCommand {
//                         command: ElbSubCommand::GetRules(GetRulesArg {
//                             listener_arn: args.arn,
//                             num: args.limit,
//                             tag: args.selector.map(|items| {
//                                 items
//                                     .into_iter()
//                                     .flat_map(|item| {
//                                         let (key, value) = item
//                                             .split_once('=')
//                                             .expect("selector validated during parsing");
//                                         [key.to_owned(), value.to_owned()]
//                                     })
//                                     .collect()
//                             }),
//                         }),
//                     }),
//                     output_format,
//                 ),
//                 GetKind::Asg(args) => (
//                     AwsHandlerCommand::Asg(AwsAsgCommand {
//                         name: args.name,
//                         command: AsgSubCommand::Get,
//                     }),
//                     output_format,
//                 ),
//                 GetKind::Route53(args) => (
//                     AwsHandlerCommand::Route53(AwsRoute53Command {
//                         command: Route53SubCommand::Get {
//                             domain: args.domain,
//                         },
//                     }),
//                     output_format,
//                 ),
//             },
//             ResourceVerb::Describe(args) => match args.resource {
//                 DescribeKind::Ec2(args) => (
//                     AwsHandlerCommand::Ec2(AwsEC2Command {
//                         command: EC2SubCommand::Describe(DescribeArg { id: args.id }),
//                     }),
//                     output_format,
//                 ),
//             },
//             ResourceVerb::Delete(args) => match args.resource {
//                 DeleteKind::Ec2(args) => (
//                     AwsHandlerCommand::Ec2(AwsEC2Command {
//                         command: EC2SubCommand::Terminate(TerminateArg {
//                             instance_id: args.id,
//                             yes: args.yes,
//                         }),
//                     }),
//                     output_format,
//                 ),
//             },
//             ResourceVerb::Scale(args) => match args.resource {
//                 ScaleKind::Asg(args) => (
//                     AwsHandlerCommand::Asg(AwsAsgCommand {
//                         name: args.name,
//                         command: AsgSubCommand::Scale(ScaleArg {
//                             min_size: args.min_size,
//                             max_size: args.max_size,
//                             desired_capacity: args.desired_capacity,
//                             yes: args.yes,
//                         }),
//                     }),
//                     output_format,
//                 ),
//             },
//             ResourceVerb::Attach(args) => match args.resource {
//                 AttachKind::Asg(args) => (
//                     AwsHandlerCommand::Asg(AwsAsgCommand {
//                         name: args.name,
//                         command: AsgSubCommand::AttachInstances(AttachInstancesArg {
//                             ids: args.ids,
//                         }),
//                     }),
//                     output_format,
//                 ),
//             },
//             ResourceVerb::Detach(args) => match args.resource {
//                 DetachKind::Asg(args) => (
//                     AwsHandlerCommand::Asg(AwsAsgCommand {
//                         name: args.name,
//                         command: AsgSubCommand::DetachInstances(DetachInstancesArg {
//                             ids: args.ids,
//                             replace: args.replace,
//                             yes: args.yes,
//                         }),
//                     }),
//                     output_format,
//                 ),
//             },
//         };
//         Ok((command, format))
//     }
// }

// impl AwsCommand {
//     pub fn normalize_resource(&mut self) -> Result<(), String> {
//         if matches!(
//             self.command,
//             AwsSubCommand::Get(_)
//                 | AwsSubCommand::Describe(_)
//                 | AwsSubCommand::Delete(_)
//                 | AwsSubCommand::Scale(_)
//                 | AwsSubCommand::Attach(_)
//                 | AwsSubCommand::Detach(_)
//         ) {
//             let command = match std::mem::replace(
//                 &mut self.command,
//                 AwsSubCommand::Login(crate::commands::aws::login::arg::AwsLoginCommand::default()),
//             ) {
//                 command @ (AwsSubCommand::Get(_)
//                 | AwsSubCommand::Describe(_)
//                 | AwsSubCommand::Delete(_)
//                 | AwsSubCommand::Scale(_)
//                 | AwsSubCommand::Attach(_)
//                 | AwsSubCommand::Detach(_)) => command,
//                 other => {
//                     self.command = other;
//                     return Ok(());
//                 }
//             };
//             let verb = match command {
//                 AwsSubCommand::Get(value) => ResourceVerb::Get(value),
//                 AwsSubCommand::Describe(value) => ResourceVerb::Describe(value),
//                 AwsSubCommand::Delete(value) => ResourceVerb::Delete(value),
//                 AwsSubCommand::Scale(value) => ResourceVerb::Scale(value),
//                 AwsSubCommand::Attach(value) => ResourceVerb::Attach(value),
//                 AwsSubCommand::Detach(value) => ResourceVerb::Detach(value),
//                 _ => unreachable!(),
//             };
//             let (command, format) =
//                 AwsResourceCommand::from_verb(verb).into_handler(self.output_format)?;
//             self.handler_command = Some((command, format));
//             self.output_format = format;
//         }
//         Ok(())
//     }
// }
