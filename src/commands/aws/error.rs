use crate::error::{AwsErrorKind, KnifeError};
use aws_sdk_ec2::error::{ProvideErrorMetadata, SdkError};

pub fn classify(code: Option<&str>) -> AwsErrorKind {
    match code.unwrap_or_default() {
        "ExpiredToken"
        | "ExpiredTokenException"
        | "InvalidClientTokenId"
        | "UnrecognizedClientException"
        | "AuthFailure"
        | "InvalidToken"
        | "UnauthorizedException" => AwsErrorKind::Auth,

        "AccessDenied" | "AccessDeniedException" | "UnauthorizedOperation" | "Forbidden" => {
            AwsErrorKind::Permission
        }

        "Throttling"
        | "ThrottlingException"
        | "RequestLimitExceeded"
        | "TooManyRequestsException" => AwsErrorKind::Throttled,

        c if c.ends_with("NotFound")
            || c.ends_with("NotFoundException")
            || c.starts_with("NoSuch") =>
        {
            AwsErrorKind::NotFound
        }

        c if c.starts_with("Validation")
            || c.starts_with("InvalidParameter")
            || c.starts_with("Invalid") =>
        {
            AwsErrorKind::Validation
        }

        _ => AwsErrorKind::Service,
    }
}
pub fn default_hint(kind: AwsErrorKind) -> Option<&'static str> {
    match kind {
        AwsErrorKind::Auth => Some("credentials may have expired; run `knife aws login`"),
        AwsErrorKind::Permission => Some("your role lacks the IAM permission for this call"),
        AwsErrorKind::Throttled => Some("AWS is rate limiting; retry in a moment"),
        _ => None,
    }
}

pub fn aws_err<E, R>(op: &'static str) -> impl FnOnce(SdkError<E, R>) -> KnifeError
where
    E: ProvideErrorMetadata + std::error::Error + Send + Sync + 'static,
    R: std::fmt::Debug + Send + Sync + 'static,
{
    move |err| {
        let (kind, detail) = match &err {
            SdkError::ServiceError(se) => {
                let e = se.err();
                let detail = format!(
                    "{}: {}",
                    e.code().unwrap_or("Unknown"),
                    e.message().unwrap_or("no message")
                );
                (classify(e.code()), Some(detail))
            }
            SdkError::TimeoutError(_) => (AwsErrorKind::Timeout, None),
            SdkError::ConstructionFailure(_) => (AwsErrorKind::InvalidRequest, None),
            SdkError::ResponseError(_) => (AwsErrorKind::InvalidResponse, None),
            SdkError::DispatchFailure(_) => (AwsErrorKind::Network, None),
            _ => (AwsErrorKind::Service, None),
        };
        KnifeError::Aws {
            op,
            kind,
            detail,
            hint: default_hint(kind),
            source: Box::new(err),
        }
    }
}
