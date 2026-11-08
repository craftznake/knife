use crate::commands::aws::error::aws_err;
use crate::commands::aws::utils::aws_datetime_to_local;
use crate::commands::aws::{
    arg::GlobalOptions,
    ec2::arg::{AwsEc2Command, Ec2Action, Ec2Describe, Ec2Get, Ec2Terminate, SearchArg},
};
use crate::error::{KnifeError, Result};
use aws_sdk_ec2::{Client, types::Instance};
use dialoguer::Confirm;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Write;
use tokio::time::{Duration, Instant, interval};

pub async fn run(cmd: AwsEc2Command, opts: &GlobalOptions) -> Result<()> {
    match cmd.command {
        Ec2Action::Get(a) => get(a, opts).await,
        Ec2Action::Describe(a) => describe(a, opts).await,
        Ec2Action::Terminate(a) => terminate(a, opts).await,
    }
}

async fn get(arg: Ec2Get, opts: &GlobalOptions) -> Result<()> {
    let client = Client::new(&opts.sdk_config);
    let search = SearchArg::try_from(arg)?;
    tracing::debug!("Searching for EC2 instances...");

    // Get instances with filters applied
    let response = client
        .describe_instances()
        .set_filters(search.build_filters())
        .send()
        .await
        .map_err(aws_err("search EC2 instances"))?;

    let mut instances = Vec::new();

    for reservation in response.reservations() {
        for instance in reservation.instances() {
            // Check if instance matches our criteria
            if matches_instance(&search, instance) {
                if opts.long() {
                    instances.push(instance.long());
                } else {
                    instances.push(instance.short());
                }
            }
        }
    }

    println!(
        "{}",
        crate::commands::aws::resource::output::render(
            &serde_json::to_value(&instances)?,
            opts.output_format,
            crate::commands::aws::resource::output::ResourceKind::Ec2,
        )?
    );
    Ok(())
}

impl SearchArg {
    fn build_filters(&self) -> Option<Vec<aws_sdk_ec2::types::Filter>> {
        use aws_sdk_ec2::types::Filter;
        let mut filters = Vec::new();

        // Filter by exact name match
        if let Some(name) = &self.name {
            filters.push(Filter::builder().name("tag:Name").values(name).build());
        }

        // Filter by private IP
        if let Some(private_ip) = &self.private_ip {
            filters.push(
                Filter::builder()
                    .name("private-ip-address")
                    .values(private_ip)
                    .build(),
            );
        }

        // Filter by public IP
        if let Some(public_ip) = &self.public_ip {
            filters.push(
                Filter::builder()
                    .name("ip-address")
                    .values(public_ip)
                    .build(),
            );
        }

        // Filter by instance ID
        if let Some(id) = &self.instance_id {
            filters.push(Filter::builder().name("instance-id").values(id).build())
        }

        // Filter by instance state
        if !self.state.is_empty() {
            // Use the specified states
            let mut state_filter = Filter::builder().name("instance-state-name");
            for state in &self.state {
                state_filter = state_filter.values(state);
            }
            filters.push(state_filter.build());
        } else {
            // Default: filter out terminated instances for better performance
            filters.push(
                Filter::builder()
                    .name("instance-state-name")
                    .values("running")
                    .values("pending")
                    .values("stopping")
                    .values("stopped")
                    .build(),
            );
        }

        if filters.is_empty() {
            return None;
        }
        Some(filters)
    }
}

fn matches_instance(arg: &SearchArg, instance: &Instance) -> bool {
    // The name filter is exact and AWS already applied it; this guards against
    // instances without a Name tag. IP/state/id filters are also done by AWS.
    match &arg.name {
        Some(name) => instance.get_name() == Some(name.as_str()),
        None => true,
    }
}

trait InstanceExt {
    fn get_name(&self) -> Option<&str>;
    fn get_tags(&self) -> HashMap<&str, &str>;
    fn get_console_url(&self) -> Option<String>;
    fn short(&self) -> Value;
    fn long(&self) -> Value;
}

impl InstanceExt for Instance {
    fn get_name(&self) -> Option<&str> {
        let tags = self.tags();
        for tag in tags {
            if tag.key() == Some("Name") {
                return tag.value();
            }
        }
        None
    }

    fn get_tags(&self) -> HashMap<&str, &str> {
        let mut tag_map = HashMap::new();
        let tags = self.tags();
        for tag in tags {
            if let (Some(key), Some(value)) = (tag.key(), tag.value()) {
                tag_map.insert(key, value);
            }
        }
        tag_map
    }

    fn short(&self) -> Value {
        let mut instance_json = json!({
            "InstanceId": self.instance_id().unwrap_or("N/A"),
            "Name": self.get_name().unwrap_or("N/A"),
            "State": self.state().and_then(|s| s.name()).map(|n| n.as_str()).unwrap_or("unknown"),
            "InstanceType": self.instance_type().map(|t| t.as_str()).unwrap_or("unknown"),
            "PrivateIpAddress": self.private_ip_address().unwrap_or("N/A"),
            "PublicIpAddress": self.public_ip_address().unwrap_or("N/A"),
        });

        // Add additional details for long format
        if let Some(launch_time) = self.launch_time() {
            instance_json["LaunchTime"] = json!(aws_datetime_to_local(launch_time).to_string());
        }

        // Add ASG information
        let tags = self.get_tags();
        for (key, value) in tags {
            if key == "aws:autoscaling:groupName" {
                instance_json["AutoScalingGroup"] = json!(value);
                break;
            }
        }

        // Add console URL
        if let Some(url) = self.get_console_url() {
            instance_json["_url"] = json!(url);
        }

        instance_json
    }

    fn long(&self) -> Value {
        let mut instance_json = self.short();

        // Add all tags
        let tags = self.get_tags();
        if !tags.is_empty() {
            instance_json["Tags"] = json!(tags);
        }

        // Add VPC ID
        if let Some(vpc_id) = self.vpc_id() {
            instance_json["VpcId"] = json!(vpc_id);
        }

        // Add Subnet ID
        if let Some(subnet_id) = self.subnet_id() {
            instance_json["SubnetId"] = json!(subnet_id);
        }

        if let Some(placement) = self.placement()
            && let Some(availability_zone) = placement.availability_zone()
        {
            instance_json["AvailabilityZone"] = json!(availability_zone);
        }

        instance_json
    }

    fn get_console_url(&self) -> Option<String> {
        self.instance_id().map(|instance_id| {
            format!(
                "https://console.aws.amazon.com/ec2/home#InstanceDetails:instanceId={}",
                instance_id
            )
        })
    }
}

async fn describe(arg: Ec2Describe, opts: &GlobalOptions) -> crate::error::Result<()> {
    let client = Client::new(&opts.sdk_config);
    let instance =
        get_instance_by_id(&client, &arg.id)
            .await?
            .ok_or_else(|| KnifeError::NotFound {
                kind: "ec2",
                name: arg.id.clone(),
                hint: None,
            })?;
    let value = if opts.long() {
        instance.long()
    } else {
        instance.short()
    };
    println!(
        "{}",
        crate::commands::aws::resource::output::render(
            &value,
            opts.output_format,
            crate::commands::aws::resource::output::ResourceKind::Ec2,
        )?
    );
    Ok(())
}

async fn terminate(arg: Ec2Terminate, opts: &GlobalOptions) -> crate::error::Result<()> {
    let client = Client::new(&opts.sdk_config);
    // Fetch instance details
    eprintln!("Fetching instance details for {}...", arg.id);
    let instance =
        get_instance_by_id(&client, &arg.id)
            .await?
            .ok_or_else(|| KnifeError::NotFound {
                kind: "ec2",
                name: arg.id.clone(),
                hint: None,
            })?;

    // Show instance details
    eprintln!("\n=== Instance Details ===");
    println!(
        "{}",
        serde_json::to_string_pretty(&instance.short()).unwrap()
    );

    // Check if instance is already terminated or terminating
    let current_state = instance
        .state()
        .and_then(|s| s.name())
        .map(|n| n.as_str())
        .unwrap_or("unknown");

    if current_state == "terminated" {
        return Err(KnifeError::InvalidInput(format!(
            "Instance {} is already terminated",
            arg.id
        )));
    }

    if current_state == "shutting-down" {
        return Err(KnifeError::InvalidInput(format!(
            "Instance {} is already shutting down",
            arg.id
        )));
    }

    // Note: Termination protection check will be caught during actual termination
    // if enabled, AWS will return an error that we'll handle gracefully

    // Check if instance is in an Auto Scaling Group
    let tags = instance.get_tags();
    let is_in_asg = tags.contains_key("aws:autoscaling:groupName");
    if is_in_asg {
        eprintln!("\n⚠️  WARNING: This instance is part of an Auto Scaling Group.");
        eprintln!("   Consider using ASG detach/terminate operations instead.");
    }

    // Confirmation prompt (unless --yes flag is used)
    if !arg.yes {
        let prompt = format!(
            "\n\tWARNING: You are about to terminate instance {}. This action cannot be undone!\n   Continue?",
            arg.id
        );
        if !Confirm::new()
            .with_prompt(prompt)
            .interact()
            .unwrap_or(false)
        {
            eprintln!("Termination cancelled.");
            return Ok(());
        }
    }

    // Step 1: Stop the instance (if not already stopped)
    if current_state != "stopped" && current_state != "stopping" {
        eprintln!("\n[Step 1/2] Stopping instance {}...", arg.id);

        client
            .stop_instances()
            .instance_ids(&arg.id)
            .send()
            .await
            .map_err(aws_err("stop EC2 instance"))?;
        eprintln!("✓ Stop request sent successfully");

        // Poll until stopped
        eprintln!("Waiting for instance to stop...");

        poll_instance_state(&client, &arg.id, "stopped").await?;

        eprintln!("✓ Instance stopped successfully");
    } else if current_state == "stopping" {
        eprintln!("\n[Step 1/2] Instance is already stopping, waiting for stop to complete...",);

        poll_instance_state(&client, &arg.id, "stopped").await?;
        eprintln!(" Instance stopped successfully");
    } else {
        eprintln!("\n[Step 1/2] Instance is already stopped, skipping stop step");
    }

    // Step 2: Terminate the instance
    eprintln!("\n[Step 2/2] Terminating instance {}...", arg.id);

    client
        .terminate_instances()
        .instance_ids(&arg.id)
        .send()
        .await
        .map_err(aws_err("terminate EC2 instance"))?;
    eprintln!("✓ Termination request sent successfully");

    // Poll until terminated
    eprintln!("Waiting for instance to terminate...");
    poll_instance_state(&client, &arg.id, "terminated").await?;

    eprintln!(
        "\nDONE: Instance {} has been successfully terminated.",
        arg.id
    );

    Ok(())
}

// Helper function to get an instance by ID
async fn get_instance_by_id(client: &Client, instance_id: &str) -> Result<Option<Instance>> {
    let response = client
        .describe_instances()
        .instance_ids(instance_id)
        .send()
        .await
        .map_err(aws_err("describe instance"))?;
    Ok(response
        .reservations()
        .iter()
        .flat_map(|reservation| reservation.instances())
        .find(|instance| instance.instance_id() == Some(instance_id))
        .cloned())
}

// Helper function to poll instance state with progress updates
// Uses tokio::select! with intervals for clean concurrent polling and rendering
async fn poll_instance_state(
    client: &Client,
    instance_id: &str,
    target_state: &str,
) -> crate::error::Result<()> {
    const MAX_ATTEMPTS: u32 = 60; // Maximum number of polling attempts (5 minutes at 5s intervals)
    const POLL_INTERVAL: Duration = Duration::from_secs(5);
    const RENDER_INTERVAL: Duration = Duration::from_millis(150);

    let client = client.clone();
    let instance_id = instance_id.to_string();
    let target_state = target_state.to_string();

    // Create intervals for polling and rendering
    let mut poll_interval = interval(POLL_INTERVAL);
    let mut render_interval = interval(RENDER_INTERVAL);

    // Skip the first tick of both intervals to ensure the full duration is waited
    poll_interval.tick().await;
    render_interval.tick().await;

    // State variables
    let start_time = Instant::now();
    let mut attempt = 0;
    let mut frame = 0;
    let mut current_state: Option<String> = None;
    let mut is_complete = false;
    let mut final_render_done = false;
    let mut error: Option<KnifeError> = None;

    // Main polling and rendering loop
    loop {
        tokio::select! {
            _ = poll_interval.tick() => {
                attempt += 1;

                if attempt > MAX_ATTEMPTS {
                    error = Some(KnifeError::Message ( format!(
                        "Timeout: Instance did not reach '{}' state within {} attempts",
                        target_state, MAX_ATTEMPTS
                    ) ));
                    is_complete = true;
                    // Will break in render branch after showing final state
                } else {
                    // Check instance state - await and immediately extract to owned values
                    let result = {
                        let instance_result = get_instance_by_id(&client, &instance_id).await;
                        match instance_result {
                            Ok(Some(instance)) => {
                                let state_str = instance
                                    .state()
                                    .and_then(|s| s.name())
                                    .map(|n| n.as_str())
                                    .unwrap_or("unknown")
                                    .to_string();
                                drop(instance);
                                Ok(Some(state_str))
                            }
                            Ok(None) => {
                                if target_state == "terminated" {
                                    Ok(None)
                                } else {
                                    Err(KnifeError::NotFound { kind: "ec2", name: instance_id.clone(), hint: None  })
                                }
                            }
                            Err(e) => {
                                Err(e)
                            }
                        }
                    };
                    match result {
                        Ok(Some(state_str)) => {
                        current_state = Some(state_str.clone());

                        if state_str == target_state {
                            is_complete = true;
                        }

                        // Check for error states
                        if target_state == "stopped" && state_str == "terminated" {
                            error = Some(KnifeError::Message("Instance was terminated before it could be stopped".to_string()));
                            is_complete = true;
                        }
                        }
                        Ok(None)=> {
                            is_complete = true;
                        },
                        Err(e)=> {
                            is_complete = true;
                            error = Some(e);
                        }

                    }

                }
            }

            _ = render_interval.tick() => {
                if is_complete && !final_render_done {
                    // Final render - clear the line completely and print on new line
                    // Use spaces to clear any leftover characters from the progress line
                    eprint!("\r{}", " ".repeat(80)); // Clear the entire line
                    eprint!("\r"); // Move back to start

                    if let Some(ref err) = error {
                        eprintln!("  Error: {}", err);
                    } else {
                        let elapsed = start_time.elapsed().as_secs();
                        let current = current_state.as_deref().unwrap_or("unknown");
                        if current == target_state || target_state == "terminated" {
                            eprintln!(
                                "  State: {} (reached target in {}s)",
                                target_state, elapsed
                            );
                        } else {
                            eprintln!(
                                "  State: {} (completed in {}s)",
                                target_state, elapsed
                            );
                        }
                    }
                    let _ = std::io::stderr().flush();
                    final_render_done = true;
                } else if !is_complete {
                    // Animate progress
                    frame += 1;
                    let elapsed = start_time.elapsed().as_secs();

                    if tracing::enabled!(tracing::Level::DEBUG) {
                        let current = current_state.as_deref().unwrap_or("checking");
                        eprintln!(
                            "\r  {} Waiting for '{}' state (current: '{}') - {}s elapsed  ",
                            get_progress_char(frame),
                            target_state,
                            current,
                            elapsed
                        );
                    } else {
                        eprintln!(
                            "\r  {} Waiting for '{}' state ({}s elapsed)  ",
                            get_progress_char(frame),
                            target_state,
                            elapsed
                        );
                    }
                    let _ = std::io::stderr().flush();
                }
            }
        }

        // Break out of loop when complete and final render has been shown
        if is_complete && final_render_done {
            break;
        };
    }

    // Check if there was an error
    if let Some(err) = error {
        return Err(err);
    }

    Ok(())
}

// Helper function to get a progress character
fn get_progress_char(attempt: usize) -> &'static str {
    match attempt % 4 {
        0 => "|",
        1 => "/",
        2 => "-",
        3 => "\\",
        _ => "|",
    }
}
