//! Reading SSO profiles and regions from an AWS config file.
//!
//! Knife treats one config file per alias (`~/.aws/conf.d/<alias>.conf`) as the
//! unit of context. Everything here therefore takes an explicit path and
//! `AWS_CONFIG_FILE` is honoured when no path is supplied.

use ini::{ini, inistr};
use std::{
    fs,
    io::IsTerminal,
    path::{Path, PathBuf},
};

use crate::{
    aliases::{self, Alias},
    commands::picker,
    error::{KnifeError, Result},
};

/// How long before expiry a cached SSO token is considered unusable.
const TOKEN_EXPIRY_SKEW_SECS: i64 = 60;

#[derive(Debug, Clone)]
pub struct SsoProfile {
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
pub fn aws_config_path() -> Result<PathBuf> {
    Ok(crate::paths::aws_config_file())
}

/// Get all SSO profiles from a specific config file using the INI parser.
/// This sorted the profiles based on profile name before return
///
/// Returns profiles that have `sso_start_url` or `sso_session` configured.
pub fn sso_profiles_from(path: &Path) -> Result<Vec<SsoProfile>> {
    if !path.exists() {
        return Err(format!("AWS config file not found: {}", path.display()).into());
    }

    let config = ini!(path.to_string_lossy().as_ref());
    let mut sso_profiles = Vec::<SsoProfile>::new();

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

        sso_profiles.push(SsoProfile {
            name: profile_name,
            start_url,
            account_id,
            role_name,
            region,
            sso_session: sso_session.map(String::to_owned),
        });
    }

    sso_profiles.sort_by_key(|p| p.name.clone());
    Ok(sso_profiles)
}

/// One profile plus the alias that owns it.
///
/// `knife login` needs the alias to pick the split config and kubeconfig, but
/// the profile name is what people type, so this is the unit both the picker
/// and shell completion work with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AliasProfile {
    pub name: String,
    pub alias: Alias,
    pub role: Option<String>,
    pub region: Option<String>,
    pub account: Option<String>,
    pub start_url: Option<String>,
}

impl AliasProfile {
    /// `grab-stg · 111111111111`, or just the alias when there is no account.
    fn help(&self) -> String {
        match self.account.as_deref() {
            Some(account) => format!("{} · {account}", self.alias.name),
            None => self.alias.name.clone(),
        }
    }

    /// `grab-stg-mesh  (grab-stg, 111111111111)` for the picker.
    fn label(&self) -> String {
        match self.account.as_deref() {
            Some(account) => format!("{}  ({}, {account})", self.name, self.alias.name),
            None => format!("{}  ({})", self.name, self.alias.name),
        }
    }
}

/// Every SSO profile in the given aliases, sorted by profile then alias.
///
/// Pure over its input so the picker and the tests share one ordering.
pub fn sso_profiles_by_alias(aliases: &[Alias]) -> Vec<AliasProfile> {
    let mut profiles: Vec<AliasProfile> = aliases
        .iter()
        .filter_map(|alias| alias.aws_config.as_ref().map(|config| (alias, config)))
        .flat_map(|(alias, config)| {
            sso_profiles_from(config)
                .unwrap_or_default()
                .into_iter()
                .map(move |profile| AliasProfile {
                    name: profile.name,
                    alias: alias.clone(),
                    account: Some(profile.account_id).filter(|id| id != "unknown"),
                    role: Some(profile.role_name).filter(|role| role != "unknown"),
                    start_url: Some(profile.start_url).filter(|role| role != "unknown"),
                    region: profile.region,
                })
        })
        .collect();
    profiles.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.alias.name.cmp(&b.alias.name))
    });
    profiles
}

/// Every SSO profile registered under the alias directories.
pub fn sso_profiles_across_aliases() -> Vec<AliasProfile> {
    sso_profiles_by_alias(&crate::aliases::list())
}

/// Completion for `knife login`'s positional: every profile name, once.
pub fn profile_completer() -> clap_complete::ArgValueCompleter {
    clap_complete::ArgValueCompleter::new(|current: &std::ffi::OsStr| {
        use clap_complete::engine::CompletionCandidate;

        let current = current.to_string_lossy();
        profile_candidates(sso_profiles_across_aliases(), &current)
            .into_iter()
            .map(|(name, help)| CompletionCandidate::new(name).help(Some(help.into())))
            .collect()
    })
}

/// `(profile, "alias · account")` pairs whose name starts with `prefix`.
///
/// Deduplicated by profile name: two aliases may declare the same profile.
fn profile_candidates(profiles: Vec<AliasProfile>, prefix: &str) -> Vec<(String, String)> {
    let mut seen = std::collections::HashSet::new();
    profiles
        .into_iter()
        .filter(|profile| profile.name.starts_with(prefix))
        .filter(|profile| seen.insert(profile.name.clone()))
        .map(|profile| {
            let help = profile.help();
            (profile.name, help)
        })
        .collect()
}

/// Account ID of the profile pinned in the current shell.
///
/// This is an offline lookup: it reads `sso_account_id` or the account in
/// `role_arn` from the active AWS config. It intentionally avoids STS so shell
/// completion stays fast and does not trigger an SSO prompt.
pub fn current_account_id() -> Option<String> {
    let profile = std::env::var("AWS_PROFILE")
        .ok()
        .filter(|profile| !profile.is_empty())
        .or_else(|| {
            std::env::var("AWS_DEFAULT_PROFILE")
                .ok()
                .filter(|profile| !profile.is_empty())
        })
        .unwrap_or_else(|| "default".to_string());
    let path = aws_config_path().ok()?;
    profile_account_id_from(&path, &profile)
}

/// Account ID configured on a specific profile.
pub fn profile_account_id_from(path: &Path, profile: &str) -> Option<String> {
    let body = fs::read_to_string(path).ok()?;
    let config = inistr!(body.as_str());
    let section = if profile == "default" {
        "default".to_string()
    } else {
        format!("profile {profile}")
    };
    let properties = config.get(&section)?;
    let value = |key: &str| -> Option<String> {
        properties
            .get(key)
            .and_then(|value| value.as_ref())
            .map(|value| value.to_owned())
    };

    value("sso_account_id")
        .or_else(|| value("role_arn").and_then(|arn| account_from_arn(&arn).map(str::to_owned)))
}

/// Extract the account segment from an ARN.
pub fn account_from_arn(arn: &str) -> Option<&str> {
    let mut parts = arn.split(':');
    if parts.next()? != "arn" {
        return None;
    }
    parts.next()?; // partition
    parts.next()?; // service
    parts.next()?; // region
    parts.next().filter(|account| !account.is_empty())
}

/// Whether `~/.aws/sso/cache` holds an unexpired access token for `start_url`.
///
/// Checking the cache keeps `knife login` from forcing a browser round
/// trip on every invocation; `aws sso login` would otherwise re-authenticate
/// unconditionally.
pub fn sso_token_valid(sso: &SsoProfile) -> bool {
    let Some(cache_dir) = crate::paths::sso_cache_dir() else {
        return false;
    };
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
pub fn profile_region_from(path: &Path, profile_name: &str) -> Option<String> {
    tracing::debug!("\nGetting profile region");

    if !path.exists() {
        tracing::debug!("AWS config file not found: {}", path.display());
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
    tracing::debug!("Profile section found for {}", section_name);

    // First, try to get region directly from profile
    if let Some(Some(region)) = section.get("region") {
        tracing::debug!("Found region directly from profile: {}", region);

        return Some(region.to_string());
    }

    tracing::debug!("Profile has no region, try to search from session config");

    // If no region, try to get it from sso-session
    if let Some(Some(sso_session_name)) = section.get("sso_session") {
        tracing::debug!("Found sso_session: {}", sso_session_name);

        let sso_section_name = format!("sso-session {}", sso_session_name);
        if let Some(sso_section) = config.get(&sso_section_name) {
            tracing::debug!("Found session config");

            if let Some(Some(sso_region)) = sso_section.get("sso_region") {
                tracing::debug!("Found region from sso-session: {}", sso_region);

                return Some(sso_region.to_string());
            }
        }
    }

    None
}

/// The row a name refers to, preferring the alias pinned in this shell.
///
/// Names are matched exactly. A prefix or an alias name would hide which alias
/// ends up pinned, and the picker already covers "I don't remember".
fn find_exact(profiles: &[AliasProfile], name: &str, current_alias: Option<&str>) -> Option<usize> {
    let mut first = None;
    for (index, profile) in profiles.iter().enumerate() {
        if profile.name != name {
            continue;
        }
        if Some(profile.alias.name.as_str()) == current_alias {
            return Some(index);
        }
        first.get_or_insert(index);
    }
    first
}

/// Resolve the positional profile name to the row to pin.
///
/// No name opens the picker over every SSO profile in every alias. A name is
/// looked up exactly and fails when it is unknown: there is no prefix, alias
/// or non-SSO fallback.
pub fn resolve_profile(query: Option<&str>) -> Result<AliasProfile> {
    let mut profiles = sso_profiles_by_alias(&aliases::list());
    let current = aliases::current_name();

    let Some(query) = query.map(str::trim).filter(|query| !query.is_empty()) else {
        return pick_profile(profiles, "Select AWS profile", current.as_deref());
    };

    match find_exact(&profiles, query, current.as_deref()) {
        Some(index) => Ok(profiles.swap_remove(index)),
        None => Err(KnifeError::NotFound {
            kind: "profile",
            name: query.to_owned(),
            hint: Some("run `knife login` to pick one from every alias"),
        }),
    }
}

/// One fuzzy picker over every profile, with the owning alias in the label.
///
/// The alias is derived from the profile's config file, so the alias step the
/// old two-picker flow required is gone.
fn pick_profile(
    mut profiles: Vec<AliasProfile>,
    prompt: &str,
    current_alias: Option<&str>,
) -> Result<AliasProfile> {
    if profiles.is_empty() {
        return Err("no AWS SSO profiles found; add one with `knife profile add`".into());
    }

    if !std::io::stdin().is_terminal() {
        return Err("interactive profile selection requires a TTY; pass a profile name".into());
    }

    let current_profile = std::env::var("AWS_PROFILE")
        .ok()
        .filter(|profile| !profile.is_empty());

    // The pane's alias groups first, then alphabetical by profile.
    profiles.sort_by(|a, b| {
        let away = |profile: &AliasProfile| Some(profile.alias.name.as_str()) != current_alias;
        away(a)
            .cmp(&away(b))
            .then_with(|| a.alias.name.cmp(&b.alias.name))
            .then_with(|| a.name.cmp(&b.name))
    });
    let default = profiles
        .iter()
        .position(|profile| Some(&profile.name) == current_profile.as_ref())
        .unwrap_or(0);

    let labels: Vec<String> = profiles.iter().map(AliasProfile::label).collect();
    match picker::pick(prompt, &labels, default)? {
        Some(index) => Ok(profiles.swap_remove(index)),
        None => Err(KnifeError::Cancelled),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_config(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "knife-aws-profiles-{}-{name}.conf",
            std::process::id()
        ))
    }

    #[test]
    fn profile_account_id_reads_sso_and_role_accounts() {
        let path = temp_config("accounts");
        fs::write(
            &path,
            r#"
[profile sso]
sso_account_id = 111111111111

[profile role]
role_arn = arn:aws:iam::222222222222:role/deploy

[profile missing]
region = ap-southeast-1
"#,
        )
        .unwrap();

        assert_eq!(
            profile_account_id_from(&path, "sso").as_deref(),
            Some("111111111111")
        );
        assert_eq!(
            profile_account_id_from(&path, "role").as_deref(),
            Some("222222222222")
        );
        assert_eq!(profile_account_id_from(&path, "missing"), None);
        assert_eq!(profile_account_id_from(&path, "nope"), None);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn profiles_across_aliases_carry_their_owner() {
        let grab = temp_config("grab");
        let dr = temp_config("dr");
        fs::write(
            &grab,
            r#"
[profile grab-stg]
sso_session = grab
sso_account_id = 111111111111
sso_role_name = Admin
sso_region = ap-southeast-1

[profile grab-stg-mesh]
sso_session = grab
sso_account_id = 111111111111
sso_role_name = Mesh
sso_region = ap-southeast-1
"#,
        )
        .unwrap();
        fs::write(
            &dr,
            r#"
[profile dr]
sso_start_url = https://example.awsapps.com/start
sso_account_id = 222222222222
sso_role_name = Admin
sso_region = us-east-1
"#,
        )
        .unwrap();

        let aliases = vec![
            crate::aliases::Alias {
                name: "grab-stg".into(),
                aws_config: Some(grab.clone()),
                kubeconfig: None,
            },
            crate::aliases::Alias {
                name: "dr".into(),
                aws_config: Some(dr.clone()),
                kubeconfig: None,
            },
        ];

        let profiles = sso_profiles_by_alias(&aliases);
        let names: Vec<(&str, &str)> = profiles
            .iter()
            .map(|profile| (profile.name.as_str(), profile.alias.name.as_str()))
            .collect();
        assert_eq!(
            names,
            vec![
                ("dr", "dr"),
                ("grab-stg", "grab-stg"),
                ("grab-stg-mesh", "grab-stg")
            ]
        );
        assert_eq!(profiles[0].account.as_deref(), Some("222222222222"));
        assert_eq!(profiles[0].alias.aws_config.as_ref(), Some(&dr));
        assert_eq!(profiles[1].role.as_deref(), Some("Admin"));

        let candidates = profile_candidates(profiles, "grab-stg");
        assert_eq!(
            candidates,
            vec![
                (
                    "grab-stg".to_string(),
                    "grab-stg · 111111111111".to_string()
                ),
                (
                    "grab-stg-mesh".to_string(),
                    "grab-stg · 111111111111".to_string()
                )
            ]
        );

        let _ = fs::remove_file(grab);
        let _ = fs::remove_file(dr);
    }

    #[test]
    fn account_from_arn_extracts_the_account_segment() {
        assert_eq!(
            account_from_arn("arn:aws:eks:ap-southeast-1:145023102554:cluster/foo"),
            Some("145023102554")
        );
        assert_eq!(
            account_from_arn("arn:aws:iam::145023102554:role/foo"),
            Some("145023102554")
        );
        assert_eq!(account_from_arn("not-an-arn"), None);
    }

    fn profile(alias: &str, name: &str) -> AliasProfile {
        AliasProfile {
            name: name.to_owned(),
            alias: Alias {
                name: alias.to_owned(),
                aws_config: Some(PathBuf::from("/dev/null")),
                kubeconfig: None,
            },
            region: None,
            role: Some("Admin".into()),
            account: Some("111111111111".into()),
            start_url: Some("https://example.awsapps.com/start".into()),
        }
    }

    #[test]
    fn find_exact_prefers_the_pinned_alias() {
        let profiles = vec![profile("other", "shared"), profile("grab-stg", "shared")];
        assert_eq!(find_exact(&profiles, "shared", Some("grab-stg")), Some(1));
    }

    #[test]
    fn find_exact_takes_the_first_match_without_a_pinned_alias() {
        let profiles = vec![profile("dr", "shared"), profile("grab-stg", "shared")];
        assert_eq!(find_exact(&profiles, "shared", None), Some(0));
        assert_eq!(find_exact(&profiles, "shared", Some("missing")), Some(0));
    }

    #[test]
    fn find_exact_does_not_guess_prefixes_or_aliases() {
        let profiles = vec![profile("grab-stg", "grab-stg-mesh")];
        assert_eq!(find_exact(&profiles, "grab", None), None);
        assert_eq!(find_exact(&profiles, "grab-stg", None), None);
        assert_eq!(find_exact(&profiles, "grab-stg-mesh", None), Some(0));
    }
}
