use crate::{
    commands::aws::{
        arg::{GlobalOptions, OutputFormat},
        error::aws_err,
    },
    error::Result,
};
use aws_sdk_eks::Client;
use clap::{Args, Subcommand};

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

async fn clusters(opts: &GlobalOptions) -> Result<()> {
    let client = Client::new(&opts.sdk_config);
    let mut names = Vec::new();
    let mut next_token = None;

    loop {
        let mut request = client.list_clusters();
        if let Some(token) = next_token.take() {
            request = request.next_token(token);
        }
        let response = request.send().await.map_err(aws_err("list EKS clusters"))?;
        names.extend(response.clusters().iter().cloned());
        next_token = response.next_token().map(str::to_owned);
        if next_token.is_none() {
            break;
        }
    }

    names.sort();
    names.dedup();

    let rendered = match opts.output_format {
        OutputFormat::Json => serde_json::to_string_pretty(&names)?,
        OutputFormat::Yaml => serde_yaml::to_string(&names)?,
        OutputFormat::Table | OutputFormat::Wide => names.join("\n"),
    };

    println!("{}", rendered);
    Ok(())
}
