use aws_sdk_eks::Client;

use crate::commands::Output;
use crate::commands::aws::{
    arg::{GlobalOptions, OutputFormat},
    eks::arg::{AwsEksCommand, ClustersArg, EksGetCommand, EksGetResource, EksSubCommand},
};

impl AwsEksCommand {
    pub async fn execute(self, opts: GlobalOptions) -> Result<Output, Box<dyn std::error::Error>> {
        let client = Client::new(&opts.sdk_config);
        match self.command {
            EksSubCommand::Get(get) => get.execute(&client, opts).await,
        }
    }
}

impl EksGetCommand {
    async fn execute(
        self,
        client: &Client,
        opts: GlobalOptions,
    ) -> Result<Output, Box<dyn std::error::Error>> {
        match self.resource {
            EksGetResource::Clusters(args) => args.execute(client, opts).await,
        }
    }
}

impl ClustersArg {
    async fn execute(
        self,
        client: &Client,
        opts: GlobalOptions,
    ) -> Result<Output, Box<dyn std::error::Error>> {
        let mut names = Vec::new();
        let mut next_token = None;

        loop {
            let mut request = client.list_clusters();
            if let Some(token) = next_token.take() {
                request = request.next_token(token);
            }
            let response = request
                .send()
                .await
                .map_err(|err| format!("Failed to list EKS clusters: {err}"))?;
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

        let output = Output::new(opts.verbose);
        output.stdout(&rendered);
        Ok(output)
    }
}
