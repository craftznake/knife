use crate::commands::aws::arg::GlobalOptions;
use crate::commands::aws::error::aws_err;
use crate::error::Result;
use aws_sdk_sts::{Client, meta::PKG_VERSION};
use serde_json::json;

pub async fn run(opts: &GlobalOptions) -> Result<()> {
    let client = Client::new(&opts.sdk_config);

    let response = client
        .get_caller_identity()
        .send()
        .await
        .map_err(aws_err("get caller identity"))?;

    // Add debug information
    tracing::debug!("STS client version: {}", PKG_VERSION);
    if let Some(region) = opts.sdk_config.region() {
        tracing::debug!("Region: {}", region);
    }

    // Set JSON data
    let data = json!({
        "UserId": response.user_id().unwrap_or("N/A"),
        "Account": response.account().unwrap_or("N/A"),
        "Arn": response.arn().unwrap_or("N/A"),
    });

    println!("{}", serde_json::to_string_pretty(&data)?);

    Ok(())
}
