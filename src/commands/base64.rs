use crate::{
    commands::utils,
    error::{KnifeError, Result},
};
use base64::prelude::*;
use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub struct Base64Command {
    #[command(subcommand)]
    pub command: Base64SubCommand,
}

#[derive(Debug, Subcommand)]
pub enum Base64SubCommand {
    /// Decode decodes a base64 hash and the value
    Decode(Base64DecodeArgs),
    /// Encode encodes a value into the base64 hash
    Encode(Base64EncodeArgs),
}

#[derive(Debug, Args)]
pub struct Base64DecodeArgs {
    /// Token to decode with, either token or stdin must be available
    #[clap(index = 1)]
    #[clap(value_parser = utils::token_or_stdin_parser, default_value = "-")]
    pub token: String,
}

#[derive(Debug, Args)]
pub struct Base64EncodeArgs {
    /// payload to encode (omit to read from stdin)
    #[clap(index = 1)]
    #[clap(value_parser = utils::token_or_stdin_parser, default_value = "-")]
    pub payload: String,
}

pub fn run(cmd: Base64Command) -> Result<()> {
    match cmd.command {
        Base64SubCommand::Encode(a) => handle_encode(a),
        Base64SubCommand::Decode(a) => handle_decode(a),
    }
}

fn handle_encode(args: Base64EncodeArgs) -> Result<()> {
    let payload_len = args.payload.len();
    let encoded = BASE64_STANDARD.encode(args.payload);
    eprintln!("Encoded {} characters", payload_len);
    println!("{}", encoded);
    Ok(())
}

fn handle_decode(args: Base64DecodeArgs) -> Result<()> {
    let result = BASE64_STANDARD.decode(args.token);
    match result {
        Ok(decoded) => {
            let decoded_len = decoded.len();
            let str = String::from_utf8(decoded).map_err(|e| format!("Decode error: {}", e))?;
            eprintln!("Decoded {} bytes", decoded_len);
            println!("{}", str);
            Ok(())
        }
        Err(err) => Err(KnifeError::Base64(err)),
    }
}
