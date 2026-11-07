use crate::{
    commands::{
        Output,
        base64::arg::{Base64Command, Base64DecodeArgs, Base64EncodeArgs, Base64SubCommand},
    },
    error::{KnifeError, Result},
};
use base64::prelude::*;

pub fn run(cmd: Base64Command) -> Result<Output> {
    match cmd.command {
        Base64SubCommand::Encode(a) => handle_encode(a),
        Base64SubCommand::Decode(a) => handle_decode(a),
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
