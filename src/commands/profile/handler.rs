use comfy_table::{Cell, ContentArrangement, ContentLineStyle, LineStyle, Table, TableStyle};
use serde::Serialize;
use std::{fs, io::IsTerminal, process::Command};

use crate::{
    aliases, aws_profiles,
    commands::{
        profile::arg::{Add, Ls, ProfileCommand, ProfileSubCommand},
        utils::setup_ctrlc,
    },
    error::{KnifeError, Result},
};

pub fn run(cmd: ProfileCommand) -> Result<()> {
    match cmd.command.unwrap_or(ProfileSubCommand::Ls(Ls::all())) {
        ProfileSubCommand::Ls(args) => list(args),
        ProfileSubCommand::Add(args) => add(args),
    }
}

/// One row: a profile section and the account/role it targets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProfileRow {
    pub profile: String,
    pub role: Option<String>,
    pub alias: String,
    pub account: Option<String>,
}

/// Pure: one row per `[profile x]` (or `[default]`) section.
///
/// Offline by design: the account comes from `sso_account_id` or the account in
/// `role_arn`, so static-key profiles have no account to show.
pub fn profiles_from(body: &str, alias: &str) -> Vec<ProfileRow> {
    let mut config = configparser::ini::Ini::new();
    let Ok(sections) = config.read(body.to_owned()) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for (section, properties) in &sections {
        // Holds the SSO endpoint, not a credential.
        if section.starts_with("sso-session") {
            continue;
        }
        let value = |key: &str| properties.get(key).and_then(|value| value.as_deref());
        let profile = section.strip_prefix("profile ").unwrap_or(section);
        let account = value("sso_account_id")
            .or_else(|| value("role_arn").and_then(aws_profiles::account_from_arn))
            .map(str::to_owned);
        let role = value("sso_role_name")
            .or_else(|| value("role_arn").and_then(role_from_arn))
            .map(str::to_owned);
        rows.push(ProfileRow {
            profile: profile.to_owned(),
            role,
            alias: alias.to_owned(),
            account,
        });
    }
    // `read` returns a HashMap, so sort for stable output.
    rows.sort_by(|a, b| a.profile.cmp(&b.profile));
    rows
}

/// `arn:aws:iam::222222222222:role/deploy` → `deploy`.
pub fn role_from_arn(arn: &str) -> Option<&str> {
    let (_, rest) = arn.split_once(":role/")?;
    Some(rest.split('/').next().unwrap_or(rest))
}

fn list(args: Ls) -> Result<()> {
    let mut rows = Vec::new();
    for alias in aliases::list() {
        if let Some(wanted) = &args.alias
            && &alias.name != wanted
        {
            continue;
        }
        let Some(path) = &alias.aws_config else {
            continue;
        };
        let body = fs::read_to_string(path).map_err(|source| KnifeError::File {
            action: "read",
            path: path.clone(),
            source,
        })?;
        rows.extend(profiles_from(&body, &alias.name));
    }
    rows.sort_by(|a, b| (&a.alias, &a.profile).cmp(&(&b.alias, &b.profile)));

    if let Some(wanted) = &args.alias
        && rows.is_empty()
    {
        return Err(format!("no profiles found in alias '{wanted}'").into());
    }

    if args.json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else if rows.is_empty() {
        println!(
            "No AWS profiles found under {}",
            crate::paths::aws_alias_dir().display()
        );
    } else {
        println!("{}", render(&rows));
    }
    Ok(())
}

fn add(args: Add) -> Result<()> {
    let alias = match args.alias {
        Some(alias) => alias,
        None => select_or_create_alias()?,
    };
    let path = aliases::create_aws_config(&alias)?;
    let before = profiles_from(&fs::read_to_string(&path).unwrap_or_default(), &alias);

    eprintln!(
        "running `aws configure sso` with AWS_CONFIG_FILE={}",
        path.display()
    );
    let mut command = Command::new("aws");
    command.args(["configure", "sso"]);
    if let Some(profile) = &args.profile {
        command.arg("--profile").arg(profile);
    }
    let status = command
        .env("AWS_CONFIG_FILE", &path)
        .status()
        .map_err(|err| format!("failed to run `aws configure sso`: {err}"))?;
    if !status.success() {
        return Err(format!("`aws configure sso` failed with code: {status}").into());
    }

    let after = profiles_from(&fs::read_to_string(&path).unwrap_or_default(), &alias);
    let added: Vec<ProfileRow> = after
        .into_iter()
        .filter(|row| !before.contains(row))
        .collect();
    if added.is_empty() {
        eprintln!("no new profile was written to {}", path.display());
    } else {
        println!("{}", render(&added));
    }
    eprintln!("start a shell with `knife login --alias {alias}`");
    Ok(())
}

/// Pick an existing alias or a new name.
fn select_or_create_alias() -> Result<String> {
    const NEW: &str = "+ new alias";
    if !std::io::stdin().is_terminal() {
        return Err("no alias given and stdin is not a TTY; pass --alias".into());
    }

    let mut items: Vec<String> = aliases::list()
        .into_iter()
        .map(|alias| alias.name)
        .collect();
    items.push(NEW.to_string());
    let labels: Vec<&str> = items.iter().map(String::as_str).collect();

    setup_ctrlc();
    let selection = dialoguer::FuzzySelect::new()
        .with_prompt("Alias to add the profile to")
        .items(&labels)
        .default(0)
        .interact_opt();
    let index = match selection {
        Ok(Some(index)) => index,
        Ok(None) | Err(_) => {
            eprintln!("\nSelection cancelled");
            return Err(KnifeError::Cancelled);
        }
    };
    if items[index] != NEW {
        return Ok(items[index].clone());
    }

    let name: String = dialoguer::Input::new()
        .with_prompt("New alias name (for example grab-stg)")
        .interact_text()?;
    let name = name.trim().to_owned();
    if !aliases::valid_name(&name) {
        return Err(KnifeError::InvalidInput(format!(
            "invalid alias name '{name}'"
        )));
    }
    Ok(name)
}

fn render(rows: &[ProfileRow]) -> String {
    let mut table = Table::new();
    table.load_style(
        TableStyle::new()
            .header_separator(LineStyle::new('├', '─', '┼', '┤'))
            .header_lines(ContentLineStyle::new('│', '│', '│'))
            .content_lines(ContentLineStyle::new('│', '│', '│'))
            .top_border(LineStyle::new('┌', '─', '┬', '┐'))
            .bottom_border(LineStyle::new('└', '─', '┴', '┘')),
    );
    table.set_content_arrangement(ContentArrangement::Dynamic);
    table.set_header(vec![
        Cell::new("PROFILE"),
        Cell::new("ROLE"),
        Cell::new("ALIAS"),
        Cell::new("ACCOUNT"),
    ]);

    for row in rows {
        table.add_row(vec![
            Cell::new(&row.profile),
            Cell::new(row.role.as_deref().unwrap_or("-")),
            Cell::new(&row.alias),
            Cell::new(row.account.as_deref().unwrap_or("-")),
        ]);
    }

    table.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
[default]
region = ap-southeast-1

[profile grab-stg-mesh]
sso_account_id = 011014824127
sso_role_name = mesh
sso_session = grab-stg

[profile deploy]
role_arn = arn:aws:iam::222222222222:role/deploy

[profile svc]
role_arn = arn:aws:iam::222222222222:role/service-role/aws/x

[sso-session grab-stg]
sso_region = ap-southeast-1
"#;

    #[test]
    fn profiles_from_reads_account_and_role_per_section() {
        let rows = profiles_from(SAMPLE, "grab-stg");
        assert_eq!(
            rows,
            vec![
                ProfileRow {
                    profile: "default".into(),
                    role: None,
                    alias: "grab-stg".into(),
                    account: None,
                },
                ProfileRow {
                    profile: "deploy".into(),
                    role: Some("deploy".into()),
                    alias: "grab-stg".into(),
                    account: Some("222222222222".into()),
                },
                ProfileRow {
                    profile: "grab-stg-mesh".into(),
                    role: Some("mesh".into()),
                    alias: "grab-stg".into(),
                    account: Some("011014824127".into()),
                },
                ProfileRow {
                    profile: "svc".into(),
                    role: Some("service-role".into()),
                    alias: "grab-stg".into(),
                    account: Some("222222222222".into()),
                },
            ]
        );
    }

    #[test]
    fn profiles_from_ignores_sso_sessions_and_broken_ini() {
        assert!(
            profiles_from(SAMPLE, "x")
                .iter()
                .all(|row| row.profile != "grab-stg")
        );
        assert!(profiles_from("not an ini [[[", "x").is_empty());
    }

    #[test]
    fn role_from_arn_takes_the_role_name() {
        assert_eq!(
            role_from_arn("arn:aws:iam::222222222222:role/deploy"),
            Some("deploy")
        );
        assert_eq!(
            role_from_arn("arn:aws:iam::222222222222:role/service-role/aws/x"),
            Some("service-role")
        );
        assert_eq!(role_from_arn("arn:aws:iam::222222222222:user/me"), None);
    }
}
