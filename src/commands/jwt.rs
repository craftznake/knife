use crate::commands::utils;
use crate::error::{KnifeError, Result};
use chrono::Utc;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

#[derive(Debug, Args)]
pub struct JwtCommand {
    #[command(subcommand)]
    pub command: JwtSubCommand,
}

#[derive(Debug, Subcommand)]
#[allow(clippy::large_enum_variant)] // "this is only parsed once at startup"
pub enum JwtSubCommand {
    /// Decode decodes a jwt token and get payload value
    Decode(JwtDecodeArgs),
    /// Encode encodes a payload and get the jwt token
    Encode(JwtEncodeArgs),
}

#[derive(Debug, Args)]
pub struct JwtDecodeArgs {
    /// Token to decode with, either token or stdin must be available
    #[clap(index = 1)]
    #[clap(value_parser = utils::token_or_stdin_parser, default_value = "-")]
    pub token: String,
}

#[derive(Debug, Args)]
pub struct JwtEncodeArgs {
    /// The algorithm to use for signing the JWT
    #[clap(long = "alg", short = 'A')]
    #[clap(value_enum)]
    #[clap(default_value = "HS256")]
    pub algorithm: SupportedAlgorithms,

    /// The kid to place in the header
    #[clap(long = "kid", short = 'k')]
    pub kid: Option<String>,

    /// JSON payload to encode (omit to read from stdin)
    #[clap(index = 1)]
    #[clap(value_parser = utils::token_or_stdin_parser, default_value = "-")]
    pub json: Option<String>,

    /// prevent typ from being added to the header
    #[clap(long)]
    #[clap(value_parser)]
    pub no_typ: bool,

    /// The secret to sign the JWT with
    #[clap(long, short = 'S')]
    pub secret: String,

    /// The time the token should expire
    /// Supports: Unix timestamps, RFC3339 (2025-09-28T18:27:21Z), ISO dates, duration (+1h, 30m)
    #[clap(long = "exp", short = 'e')]
    #[clap(num_args = 0..=1)]
    #[clap(require_equals = true)]
    #[clap(value_parser = utils::parse_duration_to_seconds)]
    #[clap(default_value = None)]
    #[clap(default_missing_value = "+30m")] // 30 minutes from now
    pub expires: Option<i64>,

    /// The issuer of the token
    #[clap(long = "iss", short = 'i')]
    pub issuer: Option<String>,

    /// The subject of the token
    #[clap(long = "sub", short = 's')]
    pub subject: Option<String>,

    /// The audience of the token
    #[clap(long = "aud", short = 'a')]
    pub audience: Option<String>,

    /// The JWT ID of the token
    #[clap(long = "jti")]
    pub jwt_id: Option<String>,

    /// The time the JWT should become valid
    /// Supports: Unix timestamps, RFC3339 (2025-09-28T18:27:21Z), ISO dates, duration (+1h, 30m)
    #[clap(long = "nbf", short = 'n')]
    #[clap(value_parser = utils::parse_duration_to_seconds)]
    pub not_before: Option<i64>,

    /// Prevent an iat claim from being automatically added
    #[clap(long)]
    pub no_iat: bool,

    /// The path of the file to write the result to
    #[arg(long = "out-file", visible_alias = "out")]
    pub output_path: Option<PathBuf>,

    /// Keep payload claims in the order they were added
    #[clap(long)]
    pub keep_payload_order: bool,
}

#[allow(clippy::upper_case_acronyms)]
#[derive(Debug, Clone, PartialEq, Eq, ValueEnum)]
#[clap(rename_all = "UPPERCASE")]
pub enum SupportedAlgorithms {
    HS256,
    HS384,
    HS512,
    RS256,
    RS384,
    RS512,
    PS256,
    PS384,
    PS512,
    ES256,
    ES384,
}

pub fn run(cmd: JwtCommand) -> Result<()> {
    match cmd.command {
        JwtSubCommand::Encode(c) => handle_encode(c),
        JwtSubCommand::Decode(c) => handle_decode(c),
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    #[serde(flatten)]
    extra: Map<String, Value>,
}
impl Claims {
    fn new() -> Self {
        Self { extra: Map::new() }
    }
}

fn handle_decode(cmd: JwtDecodeArgs) -> Result<()> {
    // Unverified parsing - ignore signature validation
    let mut validation = Validation::default();
    validation.insecure_disable_signature_validation();
    validation.validate_exp = false;
    validation.validate_nbf = false;
    validation.validate_aud = false;
    // Clear required claims - don't require any claims to be present
    validation.required_spec_claims = HashSet::new();

    // Use a dummy key since we're not validating signature
    let key = DecodingKey::from_secret(&[]);

    match decode::<Claims>(&cmd.token, &key, &validation) {
        Ok(token_data) => {
            eprintln!("JWT decoded successfully");
            let response = serde_json::json!({
                "Header": token_data.header,
                "Claims": token_data.claims.extra
            });
            println!("{}", serde_json::to_string_pretty(&response)?);
            Ok(())
        }
        Err(e) => {
            eprintln!("Failed to decode JWT: {}", e);
            Err(KnifeError::Jwt(e))
        }
    }
}
fn create_header(alg: Algorithm, kid: Option<&String>, no_typ: bool) -> Header {
    let mut header = Header::new(alg);
    if let Some(k) = kid {
        header.kid = Some(k.clone());
    }
    if no_typ {
        header.typ = None;
    }
    header
}

fn handle_encode(cmd: JwtEncodeArgs) -> Result<()> {
    let alg = translate_algorithm(&cmd.algorithm);
    let header = create_header(alg, cmd.kid.as_ref(), cmd.no_typ);

    // Build claims map
    let mut claims_map = Claims::new();

    // Add custom JSON payload if provided
    if let Some(ref json_str) = cmd.json {
        match serde_json::from_str::<Value>(json_str) {
            Ok(Value::Object(json_obj)) => {
                for (key, value) in json_obj {
                    claims_map.extra.insert(key, value);
                }
            }
            Ok(_) => return Err("JSON payload must be an object".into()),
            Err(e) => return Err(KnifeError::Json(e)),
        }
    }

    let now = Utc::now().timestamp();

    // Add standard claims
    if !cmd.no_iat {
        claims_map
            .extra
            .insert("iat".to_string(), Value::Number(now.into()));
    }

    if let Some(exp_timestamp) = cmd.expires {
        claims_map
            .extra
            .insert("exp".to_string(), Value::Number(exp_timestamp.into()));
    }

    if let Some(ref iss) = cmd.issuer {
        claims_map
            .extra
            .insert("iss".to_string(), Value::String(iss.clone()));
    }

    if let Some(ref sub) = cmd.subject {
        claims_map
            .extra
            .insert("sub".to_string(), Value::String(sub.clone()));
    }

    if let Some(ref aud) = cmd.audience {
        claims_map
            .extra
            .insert("aud".to_string(), Value::String(aud.clone()));
    }

    if let Some(ref jti) = cmd.jwt_id {
        claims_map
            .extra
            .insert("jti".to_string(), Value::String(jti.clone()));
    }

    if let Some(nbf_timestamp) = cmd.not_before {
        claims_map
            .extra
            .insert("nbf".to_string(), Value::Number(nbf_timestamp.into()));
    }

    // Create encoding key based on algorithm type
    let encoding_key = match cmd.algorithm {
        SupportedAlgorithms::HS256 | SupportedAlgorithms::HS384 | SupportedAlgorithms::HS512 => {
            // HMAC algorithms use secrets
            EncodingKey::from_secret(cmd.secret.as_bytes())
        }
        SupportedAlgorithms::RS256
        | SupportedAlgorithms::RS384
        | SupportedAlgorithms::RS512
        | SupportedAlgorithms::PS256
        | SupportedAlgorithms::PS384
        | SupportedAlgorithms::PS512 => {
            // RSA algorithms expect PEM-encoded private keys
            match EncodingKey::from_rsa_pem(cmd.secret.as_bytes()) {
                Ok(key) => key,
                Err(e) => {
                    return Err(KnifeError::InvalidInput(format!(
                        "Invalid RSA private key: {}. RSA algorithms require PEM-encoded private keys.",
                        e
                    )));
                }
            }
        }
        SupportedAlgorithms::ES256 | SupportedAlgorithms::ES384 => {
            // ECDSA algorithms expect PEM-encoded private keys
            match EncodingKey::from_ec_pem(cmd.secret.as_bytes()) {
                Ok(key) => key,
                Err(e) => {
                    return Err(KnifeError::InvalidInput(format!(
                        "Invalid ECDSA private key: {}. ECDSA algorithms require PEM-encoded private keys.",
                        e
                    )));
                }
            }
        }
    };

    // Encode JWT
    match encode(&header, &claims_map, &encoding_key) {
        Ok(token) => {
            eprintln!("JWT encoded successfully");
            let response = serde_json::json!({
                "token": token
            });
            println!("{}", serde_json::to_string_pretty(&response)?);
            Ok(())
        }
        Err(e) => Err(KnifeError::Jwt(e)),
    }
}
pub fn translate_algorithm(alg: &SupportedAlgorithms) -> Algorithm {
    match alg {
        SupportedAlgorithms::HS256 => Algorithm::HS256,
        SupportedAlgorithms::HS384 => Algorithm::HS384,
        SupportedAlgorithms::HS512 => Algorithm::HS512,
        SupportedAlgorithms::RS256 => Algorithm::RS256,
        SupportedAlgorithms::RS384 => Algorithm::RS384,
        SupportedAlgorithms::RS512 => Algorithm::RS512,
        SupportedAlgorithms::PS256 => Algorithm::PS256,
        SupportedAlgorithms::PS384 => Algorithm::PS384,
        SupportedAlgorithms::PS512 => Algorithm::PS512,
        SupportedAlgorithms::ES256 => Algorithm::ES256,
        SupportedAlgorithms::ES384 => Algorithm::ES384,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Debug, Parser)]
    struct TestArgs {
        #[command(subcommand)]
        command: TestCommand,
    }

    #[derive(Debug, clap::Subcommand)]
    enum TestCommand {
        Jwt(JwtCommand),
    }

    #[test]
    fn output_path_accepts_long_spellings_and_rejects_retired_short_flag() {
        for flag in ["--out-file", "--out"] {
            let args = TestArgs::try_parse_from([
                "knife",
                "jwt",
                "encode",
                "{}",
                "--secret",
                "secret",
                flag,
                "output.jwt",
            ])
            .expect("output flag should parse");

            match args.command {
                TestCommand::Jwt(command) => match command.command {
                    JwtSubCommand::Encode(encode) => {
                        assert_eq!(
                            encode.output_path.as_deref(),
                            Some(std::path::Path::new("output.jwt"))
                        );
                    }
                    JwtSubCommand::Decode(_) => panic!("expected encode command"),
                },
            }
        }

        assert!(
            TestArgs::try_parse_from([
                "knife",
                "jwt",
                "encode",
                "{}",
                "--secret",
                "secret",
                "-o",
                "output.jwt"
            ])
            .is_err()
        );
    }
}
