use std::path::PathBuf;

pub type BoxError = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T, E = KnifeError> = std::result::Result<T, E>;
#[derive(Debug, thiserror::Error)]
pub enum KnifeError {
    /// -- control flow
    /// The user presses Esc or Ctrl-C in a picker. main maps this to exit 130 exit code
    #[error("cancelled")]
    Cancelled,

    // ── user input ─────────────────────────────────────────────────
    /// Bad CLI value that clap couldn't catch (selector KEY=VALUE, --state + --private-ip, ...).
    #[error("{0}")]
    InvalidInput(String),

    /// A named thing doesn't exist: alias, profile, kube context, session, ELB, ...
    #[error("{kind} '{name}' not found{}", hint_suffix(.hint))]
    NotFound {
        kind: &'static str,
        name: String,
        hint: Option<&'static str>,
    },

    /// A polling loop gave up waiting (e.g. an EC2 instance never reached its target state).
    #[error("timed out: {0}")]
    Timeout(String),

    /// load_sdk_config found no credentials or no region.
    #[error("no AWS {missing} found\nHint: {}", aws_config_hint(missing))]
    AwsConfig { missing: &'static str }, // "credentials" | "region"
    //
    /// Any SdkError, sorted into a kind by aws_err().
    #[error("failed to {op}: {kind}{}{}", detail_suffix(.detail), hint_suffix(.hint))]
    Aws {
        op: &'static str, // "describe load balancers"
        kind: AwsErrorKind,
        detail: Option<String>,
        hint: Option<&'static str>, // set by aws_err, or by the call site (ASG detach)
        #[source]
        source: BoxError, // the SdkError<E, R>, kept for -v / "caused by"
    },

    // ── external programs (hc, aws sso login, $SHELL exec) ─────────
    #[error("`{program}` failed: {detail}")]
    External {
        program: &'static str,
        detail: String,
    },

    // ── local state files (~/.knife, ~/.aws/config, kubeconfig) ────
    #[error("{action} {}: {source}", path.display())]
    File {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    }, // "read" | "write"

    // ── wrapped library errors (only so `?` works) ─────────────────
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Yaml(#[from] serde_yaml::Error),
    #[error(transparent)]
    Prompt(#[from] dialoguer::Error),
    #[error(transparent)]
    Base64(#[from] base64::DecodeError),
    #[error(transparent)]
    Jwt(#[from] jsonwebtoken::errors::Error),
    #[error(transparent)]
    Utf8(#[from] std::string::FromUtf8Error),
    #[error(transparent)]
    Os(#[from] nix::errno::Errno),

    // ── migration escape hatch ─────────────────────────────────────
    /// Old `Err("...".into())` call sites. Shrink this over time.
    #[error("{0}")]
    Message(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AwsErrorKind {
    Auth,
    Permission,
    Validation,
    NotFound,
    Throttled,
    Network,
    Timeout,
    InvalidRequest,
    InvalidResponse,
    Service,
}
impl std::fmt::Display for AwsErrorKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Auth => "authentication error",
            Self::Permission => "permission denied",
            Self::Validation => "validation error",
            Self::NotFound => "not found",
            Self::Throttled => "rate limited",
            Self::Network => "network or connection error",
            Self::Timeout => "request timed out",
            Self::InvalidRequest => "invalid request",
            Self::InvalidResponse => "invalid response",
            Self::Service => "service error",
        })
    }
}

fn detail_suffix(detail: &Option<String>) -> String {
    detail
        .as_deref()
        .map(|d| format!("\n{d}"))
        .unwrap_or_default()
}

fn hint_suffix(hint: &Option<&'static str>) -> String {
    hint.map(|h| format!("\nHint: {h}")).unwrap_or_default()
}

impl KnifeError {
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Cancelled => 130,
            Self::InvalidInput(_) => 2, // same as clap usage errors
            _ => 1,
        }
    }
}
impl From<String> for KnifeError {
    fn from(s: String) -> Self {
        Self::Message(s)
    }
}
impl From<&str> for KnifeError {
    fn from(s: &str) -> Self {
        Self::Message(s.to_owned())
    }
}

fn aws_config_hint(missing: &str) -> &'static str {
    match missing {
        "region" => "pass --region, set AWS_REGION, or add a region to the profile",
        _ => "run `knife login`, or pass --profile",
    }
}
