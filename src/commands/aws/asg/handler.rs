use dialoguer::Confirm;
use serde_json::{Value, json};
use std::collections::HashMap;

use crate::commands::Output;
use crate::commands::aws::asg::arg::AttachInstancesArg;
use crate::commands::aws::error::aws_err;
use crate::commands::aws::{
    arg::GlobalOptions,
    asg::arg::{AsgSubCommand, AwsAsgCommand, DetachInstancesArg, ScaleArg},
};
use crate::error::{AwsErrorKind, KnifeError};
use aws_sdk_autoscaling::{Client, types::AutoScalingGroup};

impl AwsAsgCommand {
    pub async fn execute(self, opts: GlobalOptions) -> Result<Output, Box<dyn std::error::Error>> {
        let client = Client::new(&opts.sdk_config);
        let name = self.name.clone();
        match self.command {
            AsgSubCommand::Get => self.get_asg(&client, &opts, &name).await,
            AsgSubCommand::Scale(args) => args.execute(name, &client, &opts).await,
            AsgSubCommand::DetachInstances(args) => args.execute(name, &client, &opts).await,
            AsgSubCommand::AttachInstances(args) => args.execute(name, &client, &opts).await,
        }
    }

    async fn get_asg(
        self,
        client: &Client,
        opts: &GlobalOptions,
        name: &str,
    ) -> Result<Output, Box<dyn std::error::Error>> {
        match get_asg_details(client, name, opts.verbose).await {
            Ok(asg) => {
                let output = Output::new(opts.verbose);
                output.stdout(&crate::commands::aws::resource::output::render(
                    &asg,
                    opts.output_format,
                    crate::commands::aws::resource::output::ResourceKind::Asg,
                )?);
                Ok(output)
            }
            Err(error_msg) => Err(format!("Error getting ASG: {}", error_msg).into()),
        }
    }
}

#[allow(dead_code)]
pub async fn get_asg(
    name: String,
    opts: GlobalOptions,
) -> Result<Output, Box<dyn std::error::Error>> {
    let client = Client::new(&opts.sdk_config);
    match get_asg_details(&client, &name, opts.verbose).await {
        Ok(asg) => {
            let output = Output::new(opts.verbose);
            output.stdout(&crate::commands::aws::resource::output::render(
                &asg,
                opts.output_format,
                crate::commands::aws::resource::output::ResourceKind::Asg,
            )?);
            Ok(output)
        }
        Err(error_msg) => Err(format!("Error getting ASG: {}", error_msg).into()),
    }
}

// Reusable function to get ASG details
async fn get_asg_details(
    client: &Client,
    asg_name: &str,
    verbose: bool,
) -> Result<Value, KnifeError> {
    if asg_name.is_empty() {
        return Err(KnifeError::InvalidInput("Invalid ASG name.".to_string()));
    }

    let response = client
        .describe_auto_scaling_groups()
        .set_auto_scaling_group_names(Some(vec![asg_name.to_string()]))
        .set_max_records(Some(1))
        .send()
        .await
        .map_err(aws_err("get ASG details"))?;
    if let Some(asg) = response.auto_scaling_groups().first() {
        let asg_value = if verbose { asg.long() } else { asg.short() };
        Ok(asg_value)
    } else {
        Err(KnifeError::NotFound {
            kind: "asg",
            name: asg_name.to_string(),
            hint: None,
        })
    }
}

trait AutoScalingGroupExt {
    fn long(&self) -> Value;
    fn short(&self) -> Value;
    fn get_tags(&self) -> HashMap<String, String>;
    fn get_console_url(&self) -> Option<String>;
}
impl AutoScalingGroupExt for AutoScalingGroup {
    fn short(&self) -> Value {
        let mut record_json = json!({
            "Name": self.auto_scaling_group_name().unwrap_or("N/A"),
            "ARN": self.auto_scaling_group_arn().unwrap_or("N/A"),
            "Status": self.status().unwrap_or("N/A"),
            "Capacity": json!({
                "MinSize": self.min_size().unwrap_or(-1),
                "MaxSize": self.max_size().unwrap_or(-1),
                "Desired": self.desired_capacity().unwrap_or(-1),
                "Current": self.instances().len(),
            }),
            "HealthCheckType": self.health_check_type().unwrap_or("N/A"),
            "AvailabilityZones": self.availability_zones(),
        });

        // Add LaunchTemplate info if available
        if let Some(lt) = self.launch_template() {
            record_json["LaunchTemplate"] = json!({
                "Name": lt.launch_template_name().unwrap_or("N/A"),
                "Version": lt.version().unwrap_or("N/A"),
            });
        } else if let Some(lc_name) = self.launch_configuration_name() {
            record_json["LaunchConfiguration"] = json!(lc_name);
        }

        // Add VPC zone identifier
        if let Some(vpc_zone_id) = self.vpc_zone_identifier()
            && !vpc_zone_id.is_empty()
        {
            record_json["VPCZoneIdentifier"] = json!(vpc_zone_id);
        }

        // Add instance details
        let instances: Vec<&str> = self
            .instances()
            .iter()
            .map(|inst| inst.instance_id().unwrap_or("N/A"))
            .collect();
        if !instances.is_empty() {
            record_json["Instances"] = json!(instances);
        }

        // Add Target Group ARNs
        let target_groups: Vec<&str> = self
            .target_group_arns()
            .iter()
            .map(|s| s.as_str())
            .collect();
        if !target_groups.is_empty() {
            record_json["TargetGroups"] = json!(target_groups);
        }

        // Add console URL
        if let Some(url) = self.get_console_url() {
            record_json["_url"] = json!(url);
        }

        record_json
    }

    fn long(&self) -> Value {
        let mut record_json = self.short();

        // Add tags as HashMap for consistency with EC2/ELB handlers
        let tags = self.get_tags();
        if !tags.is_empty() {
            record_json["Tags"] = json!(tags);
        }

        // Add created time
        if let Some(created_time) = self.created_time() {
            record_json["CreatedTime"] = json!(created_time.to_string());
        }

        // Add health check configuration
        record_json["HealthCheckGracePeriod"] =
            json!(self.health_check_grace_period().unwrap_or(0));

        // Add default cooldown
        record_json["DefaultCooldown"] = json!(self.default_cooldown().unwrap_or(0));

        // Add load balancer names (classic load balancers)
        let lb_names: Vec<&str> = self
            .load_balancer_names()
            .iter()
            .map(|s| s.as_str())
            .collect();
        if !lb_names.is_empty() {
            record_json["LoadBalancerNames"] = json!(lb_names);
        }

        // Add termination policies
        let termination_policies: Vec<&str> = self
            .termination_policies()
            .iter()
            .map(|s| s.as_str())
            .collect();
        if !termination_policies.is_empty() {
            record_json["TerminationPolicies"] = json!(termination_policies);
        }

        // Add enabled metrics
        let enabled_metrics: Vec<Value> = self
            .enabled_metrics()
            .iter()
            .map(|m| {
                json!({
                    "Metric": m.metric().unwrap_or("N/A"),
                    "Granularity": m.granularity().unwrap_or("N/A"),
                })
            })
            .collect();
        if !enabled_metrics.is_empty() {
            record_json["EnabledMetrics"] = json!(enabled_metrics);
        }

        // Add suspended processes
        let suspended_processes: Vec<Value> = self
            .suspended_processes()
            .iter()
            .map(|sp| {
                json!({
                    "ProcessName": sp.process_name().unwrap_or("N/A"),
                    "SuspensionReason": sp.suspension_reason().unwrap_or("N/A"),
                })
            })
            .collect();
        if !suspended_processes.is_empty() {
            record_json["SuspendedProcesses"] = json!(suspended_processes);
        }

        // Add instance details
        let instances: Vec<Value> = self
            .instances()
            .iter()
            .map(|inst| {
                json!({
                    "InstanceId": inst.instance_id().unwrap_or("N/A"),
                    "InstanceType": inst.instance_type().unwrap_or("N/A"),
                    "AvailabilityZone": inst.availability_zone().unwrap_or("N/A"),
                    "LifecycleState": inst.lifecycle_state().map(|s| s.as_str()).unwrap_or("N/A"),
                    "HealthStatus": inst.health_status().unwrap_or("N/A"),
                    "ProtectedFromScaleIn": inst.protected_from_scale_in().unwrap_or(false),
                })
            })
            .collect();
        if !instances.is_empty() {
            record_json["Instances"] = json!(instances);
        }

        // Add new instances protected from scale in
        if let Some(protected) = self.new_instances_protected_from_scale_in() {
            record_json["NewInstancesProtectedFromScaleIn"] = json!(protected);
        }

        // Add service linked role ARN
        if let Some(role_arn) = self.service_linked_role_arn() {
            record_json["ServiceLinkedRoleARN"] = json!(role_arn);
        }

        // Add max instance lifetime
        if let Some(max_lifetime) = self.max_instance_lifetime() {
            record_json["MaxInstanceLifetime"] = json!(max_lifetime);
        }

        // Add capacity rebalance
        if let Some(capacity_rebalance) = self.capacity_rebalance() {
            record_json["CapacityRebalance"] = json!(capacity_rebalance);
        }

        record_json
    }

    fn get_tags(&self) -> HashMap<String, String> {
        let mut tag_map = HashMap::new();
        for tag in self.tags() {
            if let (Some(key), Some(value)) = (tag.key(), tag.value()) {
                tag_map.insert(key.to_string(), value.to_string());
            }
        }
        tag_map
    }

    fn get_console_url(&self) -> Option<String> {
        self.auto_scaling_group_arn().map(|arn| {
            // ARN format: arn:aws:autoscaling:region:account-id:autoScalingGroup:id:autoScalingGroupName/name
            let parts: Vec<&str> = arn.split(':').collect();
            if parts.len() >= 4 {
                let region = parts[3];
                if let Some(name) = self.auto_scaling_group_name() {
                    return format!(
                        "https://{}.console.aws.amazon.com/ec2/home?region={}#AutoScalingGroupDetails:id={};view=details",
                        region, region, urlencoding::encode(name)
                    );
                }
            };
            "https://console.aws.amazon.com/ec2/home#AutoScalingGroups:".to_string()
        })
    }
}

impl ScaleArg {
    async fn execute(
        self,
        name: String,
        client: &Client,
        opts: &GlobalOptions,
    ) -> Result<Output, Box<dyn std::error::Error>> {
        if name.is_empty() {
            return Err("Error: Invalid ASG name.".into());
        }

        // Validate min/max size relationship
        if let (Some(min), Some(max)) = (self.min_size, self.max_size)
            && min > max
        {
            return Err(format!(
                "Error: Min size ({}) cannot be greater than max size ({}).",
                min, max
            )
            .into());
        }

        let output = Output::new(opts.verbose);
        // Show ASG state before scaling
        output.stderr("ASG State BEFORE Scaling:");
        match get_asg_details(client, &name, opts.verbose).await {
            Ok(asg) => {
                output.stdout(&serde_json::to_string_pretty(&asg).unwrap());
            }
            Err(error_msg) => {
                return Err(format!("Error getting ASG: {}", error_msg).into());
            }
        }

        // Show what we're about to change
        output.stderr("Scaling to:");
        if let Some(min) = self.min_size {
            output.stderr(&format!("min size: {}", min));
        }
        if let Some(max) = self.max_size {
            output.stderr(&format!("max size: {}", max));
        }
        if let Some(desired) = self.desired_capacity {
            output.stderr(&format!("desired capacity: {}", desired));
        }

        // Confirmation prompt (unless --yes flag is used)
        if !self.yes {
            let prompt = format!("WARNING: You are about to scale ASG {}. Continue?", name);
            if !Confirm::new()
                .with_prompt(prompt)
                .interact()
                .unwrap_or(false)
            {
                output.stderr("Scaling cancelled.");
                return Ok(output);
            }
        }

        // Perform the scaling operation
        client
            .update_auto_scaling_group()
            .set_auto_scaling_group_name(Some(name.to_string()))
            .set_min_size(self.min_size)
            .set_max_size(self.max_size)
            .set_desired_capacity(self.desired_capacity)
            .send()
            .await
            .map_err(aws_err("scale ASG"))?;
        output.stderr("Scaling operation completed successfully");

        // Show ASG state after scaling
        output.stderr("ASG State AFTER Scaling:");
        match get_asg_details(client, &name, opts.verbose).await {
            Ok(asg) => {
                output.stdout(&serde_json::to_string_pretty(&asg).unwrap());
            }
            Err(error_msg) => {
                output.stderr(&format!(
                    "Warning: Error getting ASG after scaling: {}",
                    error_msg
                ));
            }
        }
        Ok(output)
    }
}

impl DetachInstancesArg {
    async fn execute(
        self,
        name: String,
        client: &Client,
        opts: &GlobalOptions,
    ) -> Result<Output, Box<dyn std::error::Error>> {
        let response = client
            .detach_instances()
            .set_instance_ids(Some(self.ids))
            .set_auto_scaling_group_name(Some(name))
            .should_decrement_desired_capacity(!self.replace)
            .send()
            .await
            .map_err(|e| match aws_err("detach instances")(e) {
                KnifeError::Aws{op, kind: AwsErrorKind::Validation, detail, source, ..} => KnifeError::Aws {
                    op,
                    kind: AwsErrorKind::Validation,
                    detail,
                    source,
                    hint: Some("detaching would drop below the minimum size; try --replace to keep capacity"),
                   },
                other => other,
            })?;
        let result = json!(
                    response
                        .activities()
                        .iter()
                        .map(|activity| {
                            json!({
                                "description": activity.description(),
                                "id": activity.activity_id(),
                                "cause": activity.cause(),
                                "time": format!("{:?} - {:?}",
                                    activity.start_time().map(|dt|{dt.to_string()}).unwrap_or("N/A".to_string()),
                                    activity.end_time().map(|dt|{dt.to_string()}).unwrap_or("N/A".to_string()),
                                ),
                                "status": activity.status_message()
                            })
                        })
                        .collect::<Vec<Value>>()
                );
        let output = Output::new(opts.verbose);
        output.stdout(&serde_json::to_string_pretty(&result).unwrap());
        Ok(output)
    }
}

impl AttachInstancesArg {
    async fn execute(
        self,
        name: String,
        client: &Client,
        opts: &GlobalOptions,
    ) -> Result<Output, Box<dyn std::error::Error>> {
        client
            .attach_instances()
            .set_instance_ids(Some(self.ids))
            .set_auto_scaling_group_name(Some(name))
            .send()
            .await
            .map_err(aws_err("attach instances"))?;
        let output = Output::new(opts.verbose);
        output.stderr("done");
        Ok(output)
    }
}
