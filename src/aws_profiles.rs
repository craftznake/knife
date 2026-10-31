//! Reading SSO profiles and regions from an AWS config file.
//!
//! Knife treats one config file per alias (`~/.aws/conf.d/<alias>.conf`) as the
//! unit of context. Everything here therefore takes an explicit path and
//! `AWS_CONFIG_FILE` is honoured when no path is supplied.

use ini::{ini, inistr};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// How long before expiry a cached SSO token is considered unusable.
const TOKEN_EXPIRY_SKEW_SECS: i64 = 60;

#[derive(Debug, Clone)]
pub struct SSOProfile {
    pub name: String,
    pub start_url: String,
    pub account_id: String,
    pub role_name: String,
    pub region: Option<String>,
    /// `sso_session` name when the profile uses the newer session layout.
    pub sso_session: Option<String>,
}

/// The config file the current process should use.
///
/// `AWS_CONFIG_FILE` wins so commands run inside a knife-pinned shell keep
/// reading the alias file rather than `~/.aws/config`.
pub fn aws_config_path() -> Result<PathBuf, Box<dyn std::error::Error>> {
    if let Some(path) = std::env::var_os("AWS_CONFIG_FILE")
        && !path.is_empty()
    {
        return Ok(PathBuf::from(path));
    }
    let home = std::env::var("HOME").map_err(|_| -> Box<dyn std::error::Error> {
        "HOME environment variable not set".into()
    })?;
    Ok(PathBuf::from(home).join(".aws/config"))
}

/// Read profiles from `~/.aws/config` or `$AWS_CONFIG_FILE`.
pub fn get_sso_profiles() -> Result<Vec<SSOProfile>, Box<dyn std::error::Error>> {
    sso_profiles_from(&aws_config_path()?)
}

/// Get all SSO profiles from a specific config file using the INI parser.
///
/// Returns profiles that have `sso_start_url` or `sso_session` configured.
pub fn sso_profiles_from(path: &Path) -> Result<Vec<SSOProfile>, Box<dyn std::error::Error>> {
    if !path.exists() {
        return Err(format!("AWS config file not found: {}", path.display()).into());
    }

    let config = ini!(path.to_string_lossy().as_ref());
    let mut sso_profiles = Vec::<SSOProfile>::new();

    for (section, properties) in config.iter() {
        let has_sso =
            properties.contains_key("sso_start_url") || properties.contains_key("sso_session");
        if !has_sso {
            continue;
        }

        // Sections are either "default" or "profile <name>"
        let profile_name = if section == "default" {
            "default".to_string()
        } else if let Some(name) = section.strip_prefix("profile ") {
            name.to_string()
        } else {
            continue;
        };

        let sso_session = properties
            .get("sso_session")
            .and_then(|value| value.as_ref());
        let session_props = sso_session.and_then(|name| config.get(&format!("sso-session {name}")));
        let session_value = |key: &str| {
            session_props
                .and_then(|properties| properties.get(key))
                .and_then(|value| value.as_ref())
                .map(String::to_owned)
        };
        let profile_value = |key: &str| {
            properties
                .get(key)
                .and_then(|value| value.as_ref())
                .map(String::to_owned)
        };

        let start_url = profile_value("sso_start_url")
            .or_else(|| session_value("sso_start_url"))
            .unwrap_or_else(|| "unknown".to_string());
        let role_name = profile_value("sso_role_name").unwrap_or_else(|| "unknown".to_string());
        let account_id = profile_value("sso_account_id").unwrap_or_else(|| "unknown".to_string());
        let region = profile_value("region").or_else(|| session_value("sso_region"));

        sso_profiles.push(SSOProfile {
            name: profile_name,
            start_url,
            account_id,
            role_name,
            region,
            sso_session: sso_session.map(String::to_owned),
        });
    }

    Ok(sso_profiles)
}

/// Whether a profile section exists, regardless of whether it uses SSO.
pub fn profile_exists(path: &Path, name: &str) -> bool {
    let Ok(body) = fs::read_to_string(path) else {
        return false;
    };
    let config = inistr!(body.as_str());
    let section = if name == "default" {
        "default".to_string()
    } else {
        format!("profile {name}")
    };
    config.contains_key(&section)
}

/// Whether `~/.aws/sso/cache` holds an unexpired access token for `start_url`.
///
/// Checking the cache keeps `knife aws login` from forcing a browser round
/// trip on every invocation; `aws sso login` would otherwise re-authenticate
/// unconditionally.
pub fn sso_token_valid(sso: &SSOProfile) -> bool {
    let Ok(home) = std::env::var("HOME") else {
        return false;
    };
    let cache_dir = PathBuf::from(home).join(".aws/sso/cache");
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return false;
    };

    let wanted = sso.start_url.trim_end_matches('#');
    let now = chrono::Utc::now();

    for entry in entries.flatten() {
        let Ok(body) = fs::read_to_string(entry.path()) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) else {
            continue;
        };
        // Legacy layout keys the token by start URL, the newer one by
        // `sso_session` name. Accept either.
        let matches_profile = match value.get("startUrl").and_then(|value| value.as_str()) {
            Some(cached_start_url) => cached_start_url.trim_end_matches('#') == wanted,
            None => match (
                value.get("sessionName").and_then(|value| value.as_str()),
                sso.sso_session.as_deref(),
            ) {
                (Some(cached_session), Some(session)) => cached_session == session,
                _ => false,
            },
        };
        if !matches_profile {
            continue;
        }
        let Some(expires_at) = value.get("expiresAt").and_then(|value| value.as_str()) else {
            continue;
        };
        let Ok(expires_at) = chrono::DateTime::parse_from_rfc3339(expires_at) else {
            continue;
        };
        if expires_at.with_timezone(&chrono::Utc)
            > now + chrono::Duration::seconds(TOKEN_EXPIRY_SKEW_SECS)
        {
            return true;
        }
    }
    false
}

/// Get the configured region for a specific profile from a config file.
pub fn profile_region_from(path: &Path, profile_name: &str, verbose: bool) -> Option<String> {
    if verbose {
        eprintln!("\nGetting profile region")
    }

    if !path.exists() {
        if verbose {
            eprintln!("AWS config file not found: {}", path.display());
        }
        return None;
    }

    let config = ini!(path.to_string_lossy().as_ref());

    // Section name is either "default" or "profile <name>"
    let section_name = if profile_name == "default" {
        "default".to_string()
    } else {
        format!("profile {}", profile_name)
    };

    let section = config.get(&section_name)?;
    if verbose {
        eprintln!("Profile section found for {}", section_name);
    }

    // First, try to get region directly from profile
    if let Some(Some(region)) = section.get("region") {
        if verbose {
            eprintln!("Found region directly from profile: {}", region);
        }
        return Some(region.to_string());
    }
    if verbose {
        eprintln!("Profile has no region, try to search from session config");
    }

    // If no region, try to get it from sso-session
    if let Some(Some(sso_session_name)) = section.get("sso_session") {
        if verbose {
            eprintln!("Found sso_session: {}", sso_session_name);
        }
        let sso_section_name = format!("sso-session {}", sso_session_name);
        if let Some(sso_section) = config.get(&sso_section_name) {
            if verbose {
                eprintln!("Found session config");
            }
            if let Some(Some(sso_region)) = sso_section.get("sso_region") {
                if verbose {
                    eprintln!("Found region from sso-session: {}", sso_region);
                }
                return Some(sso_region.to_string());
            }
        }
    }

    None
}
