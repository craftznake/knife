//! Where knife, AWS and kubectl keep their files.
//!
//! The only place that reads `HOME` and the `KNIFE_*_DIR` overrides.

use std::{
    env,
    path::{Path, PathBuf},
};

/// A non-empty environment variable as a path.
pub fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// The user's home directory.
pub fn home() -> Option<PathBuf> {
    env_path("HOME")
}

/// `~/.knife`: knife's own state.
pub fn knife_dir() -> Option<PathBuf> {
    home().map(|home| home.join(".knife"))
}

/// `~/.cache/knife/recents.json`
pub fn recents_file() -> Option<PathBuf> {
    home().map(|home| home.join(".cache/knife/recents.json"))
}

/// `~/.aws`, or `$KNIFE_AWS_DIR` / `$AWS_DIR`.
pub fn aws_dir() -> PathBuf {
    env_path("KNIFE_AWS_DIR")
        .or_else(|| env_path("AWS_DIR"))
        .or_else(|| home().map(|home| home.join(".aws")))
        .unwrap_or_else(|| PathBuf::from(".aws"))
}

/// `~/.kube`, or `$KNIFE_KUBE_DIR`.
pub fn kube_dir() -> PathBuf {
    env_path("KNIFE_KUBE_DIR")
        .or_else(|| home().map(|home| home.join(".kube")))
        .unwrap_or_else(|| PathBuf::from(".kube"))
}

/// Where per-alias AWS configs live (`conf.d` under the AWS dir).
pub fn aws_alias_dir() -> PathBuf {
    env_path("KNIFE_AWS_ALIAS_DIR").unwrap_or_else(|| aws_dir().join("conf.d"))
}

/// Where per-alias kubeconfigs live (`conf.d` under the kube dir).
pub fn kube_alias_dir() -> PathBuf {
    env_path("KNIFE_KUBE_ALIAS_DIR").unwrap_or_else(|| kube_dir().join("conf.d"))
}

/// The AWS config file: `$AWS_CONFIG_FILE`, else `config` in the AWS dir.
///
/// `AWS_CONFIG_FILE` wins so commands run inside a knife-pinned shell keep
/// reading the alias file rather than `~/.aws/config`.
pub fn aws_config_file() -> PathBuf {
    env_path("AWS_CONFIG_FILE").unwrap_or_else(|| aws_dir().join("config"))
}

/// The AWS CLI's SSO token cache. The CLI always writes it under `~/.aws`.
pub fn sso_cache_dir() -> Option<PathBuf> {
    home().map(|home| home.join(".aws/sso/cache"))
}

/// `path` with the home directory shown as `~`.
pub fn shorten(path: &Path) -> String {
    match home()
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(relative) => format!("~/{}", relative.display()),
        None => path.display().to_string(),
    }
}
