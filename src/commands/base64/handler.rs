use base64::prelude::*;

use crate::{
    commands::{
        CommandHandler, Output,
        base64::arg::{Base64Command, Base64DecodeArgs, Base64EncodeArgs, Base64SubCommand},
    },
    error::{KnifeError, Result},
};

pub struct Base64Handler {
    cmd: Base64Command,
}

impl Base64Handler {
    pub fn new(cmd: Base64Command) -> Self {
        Base64Handler { cmd }
    }
}

impl CommandHandler for Base64Handler {
    async fn execute(self) -> Result<Output> {
        match self.cmd.command {
            Base64SubCommand::Encode(encode_args) => handle_encode(encode_args),
            Base64SubCommand::Decode(decode_args) => handle_decode(decode_args),
        }
    }
}
fn handle_encode(args: Base64EncodeArgs) -> Result<Output> {
    let payload_len = args.payload.len();
    let encoded = BASE64_STANDARD.encode(args.payload);
    let output = Output::new(false);
    output.stderr(&format!("Encoded {} characters", payload_len));
    output.stdout(&encoded);
    Ok(output)
}

fn handle_decode(args: Base64DecodeArgs) -> Result<Output> {
    let result = BASE64_STANDARD.decode(args.token);
    match result {
        Ok(decoded) => {
            let decoded_len = decoded.len();
            let str = String::from_utf8(decoded).map_err(|e| format!("Decode error: {}", e))?;
            let output = Output::new(false);
            output.stderr(&format!("Decoded {} bytes", decoded_len));
            output.stdout(&str);
            Ok(output)
        }
        Err(err) => Err(KnifeError::Base64(err)),
    }
}
