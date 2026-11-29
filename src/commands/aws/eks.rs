use crate::{
    commands::aws::{
        arg::GlobalOptions,
        error::aws_err,
        resource::output::{ResourceKind, render},
    },
    error::Result,
};
use aws_config::Region;
use aws_sdk_eks::Client;
use clap::{Args, Subcommand};
use serde_json::{Value, json};

/// Operate on EKS resources.
#[derive(Debug, Args)]
pub struct EksCommand {
    #[command(subcommand)]
    pub command: EksAction,
}

/// EKS operations.
#[derive(Debug, Subcommand)]
pub enum EksAction {
    /// List EKS cluster names.
    Clusters,
}

pub async fn run(cmd: &EksCommand, opts: &GlobalOptions) -> Result<()> {
    match &cmd.command {
        EksAction::Clusters => clusters(opts).await,
    }
}

#[derive(Debug, Clone)]
struct EksCluster {
    name: String,
}

impl EksCluster {
    fn console_url(&self, region: Option<&Region>) -> String {
        if let Some(region) = region {
            return format!(
                "https://{}.console.aws.amazon.com/eks/clusters/{}",
                region.to_string(),
                self.name
            );
        } else {
            return format!("https://console.aws.amazon.com/eks/clusters/{}", self.name,);
        }
    }
    fn json(&self, region: Option<&Region>) -> Value {
        json!({
            "Name": self.name,
            "_url": self.console_url(region)
        })
    }
}

async fn clusters(opts: &GlobalOptions) -> Result<()> {
    let client = Client::new(&opts.sdk_config);
    let mut clusters: Vec<EksCluster> = Vec::new();
    let mut next_token = None;

    loop {
        let mut request = client.list_clusters();
        if let Some(token) = next_token.take() {
            request = request.next_token(token);
        }
        let response = request.send().await.map_err(aws_err("list EKS clusters"))?;
        if response.clusters.is_none() {
            break;
        }

        for name in response.clusters().iter() {
            clusters.push(EksCluster {
                name: name.to_string(),
            });
        }
        next_token = response.next_token().map(str::to_owned);
        if next_token.is_none() {
            break;
        }
    }
    let cluster_data: Vec<Value> = clusters
        .iter()
        .map(|c| c.json(opts.sdk_config.region()))
        .collect();

    println!(
        "{}",
        render(
            &serde_json::to_value(&cluster_data)?,
            opts.output_format,
            ResourceKind::EksCluster,
        )?
    );

    Ok(())
}
