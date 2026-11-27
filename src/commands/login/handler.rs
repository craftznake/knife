use std::{
    collections::BTreeMap,
    fs,
    io::{IsTerminal, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{self, Command},
};

use crate::{
    aliases::{self, Alias},
    aws_profiles,
    commands::{login::arg::LoginCommand, picker},
    error::{KnifeError, Result},
    hc, kubeconfig, sessions,
};

impl LoginCommand {
    pub fn execute(self) -> Result<()> {
        migrate_legacy_state();

        if self.hc && !hc::available() {
            return Err("`--hc` requires herdr-core's `hc` on PATH".into());
        }
        let use_hc = self.hc;

        if sessions::current_id().is_some() {
            eprintln!(
                "note: already inside a knife session; the new alias replaces it in this pane",
            );
        }

        let requested_alias = self.alias.clone();
        let query = self.profile.clone().or(self.target.clone());
        let context_arg = self.context.clone();

        let (alias, profile) = resolve_target(requested_alias.as_deref(), query.as_deref())?;
        let config_path = alias.aws_config.clone().ok_or_else(|| {
            format!(
                "alias '{}' has no AWS config file (expected {})",
                alias.name,
                aliases::aws_config_path_for(&alias.name).display()
            )
        })?;

        let sso_profile = aws_profiles::sso_profiles_from(&config_path)
            .unwrap_or_default()
            .into_iter()
            .find(|candidate| candidate.name == profile);

        // Only talk to the browser when the cached token is gone or expired.
        match &sso_profile {
            Some(sso) if aws_profiles::sso_token_valid(sso) => {
                eprintln!("SSO session for '{profile}' is still valid, skipping `aws sso login`");
            }
            Some(_) => {
                eprintln!("SSO session for '{profile}' is missing or expired, starting login");
                sso_login(&profile, &config_path)?;
            }
            None => eprintln!(
                "'{profile}' has no sso_session/sso_start_url in {}, skipping SSO login",
                config_path.display()
            ),
        }

        let region = sso_profile
            .as_ref()
            .and_then(|sso| sso.region.clone())
            .or_else(|| aws_profiles::profile_region_from(&config_path, &profile))
            .or_else(|| std::env::var("AWS_REGION").ok());

        let kube = resolve_kube(&alias, context_arg.as_deref())?;

        let shell = self
            .shell
            .or_else(|| std::env::var("SHELL").ok())
            .filter(|shell| !shell.is_empty())
            .unwrap_or_else(|| "/bin/sh".to_string());

        let session_id = sessions::new_id();
        let kubeconfig = prepare_kubeconfig(&session_id, &kube)?;
        let session = sessions::Session {
            id: session_id,
            pid: process::id(),
            hc_terminal: None,
            profile: profile.clone(),
            alias: Some(alias.name.clone()),
            aws_config: Some(config_path.display().to_string()),
            kubeconfig: kubeconfig.as_ref().map(|path| path.display().to_string()),
            kube_context: kube.context.clone(),
            region: region.clone(),
            tty: tty_name(),
            tmux_pane: std::env::var("TMUX_PANE").ok(),
            cwd: std::env::current_dir()
                .ok()
                .map(|path| path.display().to_string()),
            started_at: sessions::now(),
        };
        if use_hc {
            return start_hc_session(session, &shell);
        }

        if let Err(err) = sessions::record(&session) {
            eprintln!("warning: could not record session: {err}");
        }

        pin_and_exec(&session, &shell)
    }
}

/// What the positional/`--profile` argument named.
#[derive(Debug, PartialEq, Eq)]
enum Match {
    /// One profile owns the name: `(alias, profile)`.
    Profile(String, String),
    /// The name is an alias; the profile still has to be picked.
    Alias(String),
    /// Several profiles share the prefix: `(alias, profile)` pairs.
    Ambiguous(Vec<(String, String)>),
    Nothing,
}

/// Resolve the positional/`--profile` argument to one profile.
///
/// A profile beats an alias with the same name, because profiles are what
/// people type. Exact names win over prefixes, and an ambiguous result opens
/// the picker instead of guessing.
fn match_target(
    query: &str,
    profiles: &[aws_profiles::AliasProfile],
    alias_names: &[String],
    current_alias: Option<&str>,
) -> Match {
    let query = query.trim();
    if query.is_empty() {
        return Match::Nothing;
    }

    let exact: Vec<&aws_profiles::AliasProfile> = profiles
        .iter()
        .filter(|profile| profile.name == query)
        .collect();
    match exact.as_slice() {
        [only] => return Match::Profile(only.alias.clone(), only.name.clone()),
        [] => {}
        many => {
            // The same profile name in several aliases: the pinned alias wins.
            if let Some(hit) = many
                .iter()
                .find(|profile| Some(profile.alias.as_str()) == current_alias)
            {
                return Match::Profile(hit.alias.clone(), hit.name.clone());
            }
            return Match::Ambiguous(
                many.iter()
                    .map(|profile| (profile.alias.clone(), profile.name.clone()))
                    .collect(),
            );
        }
    }

    if alias_names.iter().any(|alias| alias == query) {
        return Match::Alias(query.to_owned());
    }

    let prefixed: Vec<&aws_profiles::AliasProfile> = profiles
        .iter()
        .filter(|profile| profile.name.starts_with(query))
        .collect();
    match prefixed.as_slice() {
        [only] => Match::Profile(only.alias.clone(), only.name.clone()),
        [] => {
            let alias_prefixes: Vec<&String> = alias_names
                .iter()
                .filter(|alias| alias.starts_with(query))
                .collect();
            match alias_prefixes.as_slice() {
                [only] => Match::Alias((*only).clone()),
                _ => Match::Nothing,
            }
        }
        many => Match::Ambiguous(
            many.iter()
                .map(|profile| (profile.alias.clone(), profile.name.clone()))
                .collect(),
        ),
    }
}

fn resolve_target(requested_alias: Option<&str>, query: Option<&str>) -> Result<(Alias, String)> {
    // `--alias` scopes everything: the query is then only a profile name.
    if let Some(name) = requested_alias {
        let alias = find_alias(name)?;
        let config = alias.aws_config.clone().ok_or_else(|| {
            format!(
                "alias '{name}' has no AWS config file (expected {})",
                aliases::aws_config_path_for(name).display()
            )
        })?;
        let profile = match query {
            Some(profile) if aws_profiles::profile_exists(&config, profile) => profile.to_owned(),
            Some(profile) => {
                return Err(KnifeError::NotFound {
                    kind: "profile",
                    name: profile.to_owned(),
                    hint: Some("run `knife profile ls` to see the profiles in this alias"),
                });
            }
            None => {
                let rows = aws_profiles::sso_profiles_by_alias(std::slice::from_ref(&alias));
                pick_profile(rows, &format!("Select AWS SSO profile ({name})"))?.name
            }
        };
        return Ok((alias, profile));
    }

    let all = aliases::list();
    let profiles = aws_profiles::sso_profiles_by_alias(&all);
    let alias_names: Vec<String> = all
        .iter()
        .filter(|alias| alias.has_aws_config())
        .map(|alias| alias.name.clone())
        .collect();
    let current_alias = aliases::current().map(|alias| alias.name);

    let Some(query) = query else {
        let picked = pick_profile(profiles, "Select AWS profile")?;
        return Ok((find_alias(&picked.alias)?, picked.name));
    };

    // An exact `[profile <query>]` section that is not SSO (static keys,
    // `role_arn`) is still a valid thing to pin. It has to be checked here
    // because `match_target` only sees the SSO list, and it must still beat an
    // alias of the same name.
    let explicit = explicit_profiles_in(&all, query);

    match match_target(query, &profiles, &alias_names, current_alias.as_deref()) {
        Match::Profile(alias, profile) => Ok((find_alias(&alias)?, profile)),
        Match::Alias(name) => {
            if let Some(profile) = resolve_explicit(
                explicit,
                current_alias.as_deref(),
                &format!("Select AWS profile '{query}'"),
            )? {
                return Ok((find_alias(&profile.alias)?, profile.name));
            }
            let alias = find_alias(&name)?;
            let rows = aws_profiles::sso_profiles_by_alias(std::slice::from_ref(&alias));
            let profile = pick_profile(rows, &format!("Select AWS SSO profile ({name})"))?.name;
            Ok((alias, profile))
        }
        Match::Ambiguous(candidates) => {
            let rows: Vec<aws_profiles::AliasProfile> = profiles
                .into_iter()
                .filter(|profile| {
                    candidates
                        .iter()
                        .any(|(alias, name)| alias == &profile.alias && name == &profile.name)
                })
                .collect();
            let picked = pick_profile(rows, &format!("Select AWS profile matching '{query}'"))?;
            Ok((find_alias(&picked.alias)?, picked.name))
        }
        Match::Nothing => match resolve_explicit(
            explicit,
            current_alias.as_deref(),
            &format!("Select AWS profile '{query}'"),
        )? {
            Some(profile) => Ok((find_alias(&profile.alias)?, profile.name)),
            None => Err(KnifeError::NotFound {
                kind: "profile or alias",
                name: query.to_owned(),
                hint: Some("run `knife profile ls` to list profiles"),
            }),
        },
    }
}

/// Use the current alias' entry, the only entry, or ask.
fn resolve_explicit(
    mut rows: Vec<aws_profiles::AliasProfile>,
    current_alias: Option<&str>,
    prompt: &str,
) -> Result<Option<aws_profiles::AliasProfile>> {
    if rows.is_empty() {
        return Ok(None);
    }
    if rows.len() == 1 {
        return Ok(rows.pop());
    }
    if let Some(current) = current_alias
        && let Some(index) = rows.iter().position(|row| row.alias == current)
    {
        return Ok(Some(rows.swap_remove(index)));
    }
    Ok(Some(pick_profile(rows, prompt)?))
}

/// Profiles declared under `query`, including non-SSO ones.
///
/// `sso_profiles_by_alias` is what the picker and completion use, but an
/// explicit name can point at a static-key or `role_arn` profile; those still
/// pin a valid environment, they just skip the `aws sso login` step.
fn explicit_profiles_in(aliases: &[Alias], query: &str) -> Vec<aws_profiles::AliasProfile> {
    aliases
        .iter()
        .filter_map(|alias| {
            let config = alias.aws_config.clone()?;
            if !aws_profiles::profile_exists(&config, query) {
                return None;
            }
            Some(aws_profiles::AliasProfile {
                name: query.to_owned(),
                alias: alias.name.clone(),
                account: aws_profiles::profile_account_id_from(&config, query),
                role: None,
                region: aws_profiles::profile_region_from(&config, query),
                config,
            })
        })
        .collect()
}

fn find_alias(name: &str) -> Result<Alias> {
    aliases::find(name).ok_or_else(|| {
        format!(
            "alias '{name}' not found under {}; create {} first",
            crate::paths::aws_alias_dir().display(),
            aliases::aws_config_path_for(name).display()
        )
        .into()
    })
}

/// One fuzzy picker over every profile, with the owning alias in the label.
///
/// The alias is derived from the profile's config file, so the alias step the
/// old two-picker flow required is gone.
fn pick_profile(
    mut profiles: Vec<aws_profiles::AliasProfile>,
    prompt: &str,
) -> Result<aws_profiles::AliasProfile> {
    if profiles.is_empty() {
        return Err("no AWS SSO profiles found; add one with `knife profile add`".into());
    }

    if !std::io::stdin().is_terminal() {
        return Err("interactive profile selection requires a TTY; pass a profile name".into());
    }

    let current_alias = aliases::current().map(|alias| alias.name);
    let current_profile = std::env::var("AWS_PROFILE")
        .ok()
        .filter(|profile| !profile.is_empty());

    // The pane's alias groups first, then alphabetical by profile.
    profiles.sort_by(|a, b| {
        let away =
            |profile: &aws_profiles::AliasProfile| Some(&profile.alias) != current_alias.as_ref();
        away(a)
            .cmp(&away(b))
            .then_with(|| a.alias.cmp(&b.alias))
            .then_with(|| a.name.cmp(&b.name))
    });
    let default = profiles
        .iter()
        .position(|profile| Some(&profile.name) == current_profile.as_ref())
        .unwrap_or(0);

    let labels: Vec<String> = profiles
        .iter()
        .map(|profile| match &profile.account {
            Some(account) => format!("{}  ({}, {account})", profile.name, profile.alias),
            None => format!("{}  ({})", profile.name, profile.alias),
        })
        .collect();
    match picker::pick(prompt, &labels, default)? {
        Some(index) => Ok(profiles.swap_remove(index)),
        None => Err(KnifeError::Cancelled),
    }
}

struct KubePin {
    source: Option<PathBuf>,
    current: Option<String>,
    context: Option<String>,
}

fn resolve_kube(alias: &Alias, requested: Option<&str>) -> Result<KubePin> {
    let Some(source) = alias.kubeconfig.clone() else {
        if requested.is_some() {
            return Err(format!(
                "alias '{}' has no kubeconfig (expected {})",
                alias.name,
                aliases::kubeconfig_path_for(&alias.name).display()
            )
            .into());
        }
        return Ok(KubePin {
            source: None,
            current: None,
            context: None,
        });
    };

    let info = kubeconfig::inspect(&source)?;
    let context = match requested {
        Some(name) => {
            if !info.has_context(name) {
                return Err(format!(
                    "context '{name}' not found in {} (available: {})",
                    source.display(),
                    info.contexts.join(", ")
                )
                .into());
            }
            Some(name.to_string())
        }
        None => info.current_context.clone(),
    };

    Ok(KubePin {
        source: Some(source),
        current: info.current_context,
        context,
    })
}

fn prepare_kubeconfig(session_id: &str, kube: &KubePin) -> Result<Option<PathBuf>> {
    if kube.source.is_none() {
        return Ok(None);
    }
    let destination =
        sessions::kubeconfig_path(session_id).ok_or_else(|| KnifeError::NotFound {
            kind: "kubeconfig",
            name: session_id.into(),
            hint: Some("could not resolve sessions directory"),
        })?;
    prepare_kubeconfig_at(kube, &destination)
}

/// Give one session its own kubeconfig.
///
/// `kube use` and `kube ns` edit the file `KUBECONFIG` points at, so handing
/// every session the shared `<alias>.yaml` let one pane's switch silently
/// re-point another pane at a different cluster. The copy makes
/// `current-context` and the namespace session state, and leaves the alias
/// directory a read-only registry for knife.
fn prepare_kubeconfig_at(kube: &KubePin, destination: &Path) -> Result<Option<PathBuf>> {
    let Some(source) = kube.source.as_ref() else {
        return Ok(None);
    };

    match kube.context.as_ref() {
        Some(context) if kube.current.as_deref() != Some(context.as_str()) => {
            kubeconfig::write_with_context(source, destination, context)?;
        }
        // The alias file already points where we want (or has no
        // current-context): copy the bytes so comments survive.
        _ => {
            let body = fs::read(source).map_err(|err| KnifeError::File {
                action: "read",
                path: source.clone(),
                source: err,
            })?;
            crate::fsutil::write_private(destination, &body).map_err(|err| KnifeError::File {
                action: "write",
                path: destination.to_path_buf(),
                source: err,
            })?;
        }
    }

    Ok(Some(destination.to_path_buf()))
}

/// `~/.knife/knife.toml` and `~/.knife/shell/shell.*` were the old
/// "last used profile" state, which leaked across panes. Sessions are
/// env-pinned now, so drop the leftovers once, visibly.
fn migrate_legacy_state() {
    let Ok(dir) = sessions::config_dir() else {
        return;
    };
    let last_profile = dir.join("knife.toml");
    let shell_dir = dir.join("shell");
    let had_last_profile = last_profile.is_file();
    let had_shell_snippets = shell_dir.is_dir();
    if !had_last_profile && !had_shell_snippets {
        return;
    }

    let _ = fs::remove_file(&last_profile);
    let _ = fs::remove_dir_all(&shell_dir);
    eprint!("removed legacy ~/.knife state (knife.toml, shell/); sessions are env-pinned now");
}

/// Replace this process with a shell whose env is pinned to the session.
///
/// `exec` (rather than spawn + wait) keeps a single process in the pane, so
/// signals, job control and the shell's exit code behave as if you had
/// started the shell yourself.
fn pin_and_exec(session: &sessions::Session, shell: &str) -> Result<()> {
    eprintln!(
        "knife session {}: alias={} profile={} region={} context={} (exit the shell to leave)",
        session.id,
        session.alias.as_deref().unwrap_or("-"),
        session.profile,
        session.region.as_deref().unwrap_or("-"),
        session.kube_context.as_deref().unwrap_or("-"),
    );

    // Terminal title only: starship's `[aws]` module renders $profile from
    // AWS_PROFILE, so there is no need to rewrite PS1.
    let mut stdout = std::io::stdout();
    let _ = write!(
        stdout,
        "\x1b]0;knife: {}/{}\x07",
        session.alias.as_deref().unwrap_or("-"),
        session.profile
    );
    let _ = stdout.flush();

    let mut command = Command::new(shell);
    // Remove inherited context first; `pinned_env` then sets what this
    // session owns. A missing KUBECONFIG/AWS_CONFIG_FILE must not leak in
    // from the pane that launched knife.
    for key in sessions::pinned_env_remove(session) {
        command.env_remove(key);
    }
    command.envs(sessions::pinned_env(session));

    let err = command.exec();
    // Only reachable when exec itself failed.
    sessions::remove(&session.id);
    Err(format!("failed to exec {shell}: {err}").into())
}

/// Start an hc-backed session, attach to it, and leave it alive on detach.
fn start_hc_session(mut session: sessions::Session, shell: &str) -> Result<()> {
    let labels = hc_labels(&session);
    let env = sessions::pinned_env(&session);
    let cwd = session
        .cwd
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or(std::env::current_dir()?);
    let name = format!("knife-{}", session.id);

    let terminal = match hc::start(&hc::Start {
        name: &name,
        cwd: &cwd,
        labels: &labels,
        env: &env,
        remove_env: &sessions::pinned_env_remove(&session),
        shell,
    }) {
        Ok(terminal) => terminal,
        Err(err) => {
            // Do not leave a private kubeconfig behind for a terminal that
            // never started.
            sessions::remove(&session.id);
            return Err(KnifeError::External {
                program: "hc",
                detail: format!("{err}"),
            });
        }
    };

    session.hc_terminal = Some(terminal.address.clone());
    if let Some(pid) = terminal.pid {
        session.pid = pid;
    }
    if let Err(err) = sessions::record(&session) {
        eprintln!("warning: could not record session: {err}");
    }

    eprintln!(
        "knife session {}: alias={} profile={} region={} context={} hc={} (ctrl+\\ detaches; `knife session switch {}` reattaches)",
        session.id,
        session.alias.as_deref().unwrap_or("-"),
        session.profile,
        session.region.as_deref().unwrap_or("-"),
        session.kube_context.as_deref().unwrap_or("-"),
        terminal.address,
        session.id,
    );

    let err = hc::attach(&terminal.address);
    Err(format!(
        "failed to attach to hc terminal '{}': {err}",
        terminal.address
    )
    .into())
}

fn hc_labels(session: &sessions::Session) -> BTreeMap<String, String> {
    let mut labels = BTreeMap::new();
    labels.insert("knife.managed".to_string(), "1".to_string());
    labels.insert("knife.session".to_string(), session.id.clone());
    labels.insert("knife.profile".to_string(), session.profile.clone());
    labels.insert("knife.started".to_string(), session.started_at.to_string());
    if let Some(alias) = &session.alias {
        labels.insert("knife.alias".to_string(), alias.clone());
    }
    if let Some(region) = &session.region {
        labels.insert("knife.region".to_string(), region.clone());
    }
    if let Some(context) = &session.kube_context {
        labels.insert("knife.context".to_string(), context.clone());
    }
    if let Some(aws_config) = &session.aws_config {
        labels.insert("knife.aws_config".to_string(), aws_config.clone());
    }
    if let Some(kubeconfig) = &session.kubeconfig {
        labels.insert("knife.kubeconfig".to_string(), kubeconfig.clone());
    }
    if let Some(cwd) = &session.cwd {
        labels.insert("knife.cwd".to_string(), cwd.clone());
    }
    labels
}

fn sso_login(profile: &str, config_path: &Path) -> Result<()> {
    match Command::new("aws")
        .arg("sso")
        .arg("login")
        .arg("--profile")
        .arg(profile)
        .env("AWS_CONFIG_FILE", config_path)
        .status()
    {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("SSO login failed with code: {}", status).into()),
        Err(err) => Err(format!("Failed to login SSO: {}", err).into()),
    }
}

#[cfg(unix)]
fn tty_name() -> Option<String> {
    nix::unistd::ttyname(std::io::stdin())
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
}

#[cfg(not(unix))]
fn tty_name() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aws_profiles::AliasProfile;

    fn profile(alias: &str, name: &str) -> AliasProfile {
        AliasProfile {
            name: name.to_owned(),
            alias: alias.to_owned(),
            config: PathBuf::from("/dev/null"),
            account: None,
            role: None,
            region: None,
        }
    }

    fn aliases(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn profile_beats_alias_with_the_same_name() {
        let profiles = vec![
            profile("grab-stg", "grab-stg"),
            profile("grab-stg", "grab-stg-mesh"),
        ];
        assert_eq!(
            match_target("grab-stg", &profiles, &aliases(&["grab-stg"]), None),
            Match::Profile("grab-stg".into(), "grab-stg".into())
        );
    }

    #[test]
    fn alias_is_used_when_no_profile_matches() {
        let profiles = vec![profile("craftznake", "craftznake-prod")];
        assert_eq!(
            match_target("craftznake", &profiles, &aliases(&["craftznake"]), None),
            Match::Alias("craftznake".into())
        );
    }

    #[test]
    fn unique_prefix_resolves_to_the_profile() {
        let profiles = vec![profile("grab-stg", "grab-stg-mesh")];
        assert_eq!(
            match_target("grab-stg-m", &profiles, &aliases(&["grab-stg"]), None),
            Match::Profile("grab-stg".into(), "grab-stg-mesh".into())
        );
    }

    #[test]
    fn ambiguous_prefix_lists_candidates_for_the_picker() {
        let profiles = vec![profile("grab-stg", "grab-stg"), profile("dr", "grab-dr")];
        assert_eq!(
            match_target("grab", &profiles, &aliases(&["grab-stg", "dr"]), None),
            Match::Ambiguous(vec![
                ("grab-stg".into(), "grab-stg".into()),
                ("dr".into(), "grab-dr".into())
            ])
        );
    }

    #[test]
    fn current_alias_wins_when_a_profile_name_exists_in_several() {
        let profiles = vec![profile("other", "shared"), profile("grab-stg", "shared")];
        assert_eq!(
            match_target(
                "shared",
                &profiles,
                &aliases(&["other", "grab-stg"]),
                Some("grab-stg")
            ),
            Match::Profile("grab-stg".into(), "shared".into())
        );
    }

    #[test]
    fn session_kubeconfig_is_a_copy_and_the_alias_file_stays_put() {
        let root = std::env::temp_dir().join(format!("knife-login-kube-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("grab-stg.yaml");
        let destination = root.join("sessions/1.kubeconfig");
        let body = "apiVersion: v1\nkind: Config\ncurrent-context: a\ncontexts:\n- name: a\n  context: {cluster: c1, user: u}\n- name: b\n  context: {cluster: c2, user: u}\nclusters:\n- {name: c1, cluster: {server: https://a}}\n- {name: c2, cluster: {server: https://b}}\nusers:\n- {name: u, user: {}}\n";
        std::fs::write(&source, body).unwrap();

        // The alias file already selects `a`: byte copy, comments intact.
        let pinned = prepare_kubeconfig_at(
            &KubePin {
                source: Some(source.clone()),
                current: Some("a".into()),
                context: Some("a".into()),
            },
            &destination,
        )
        .unwrap();
        assert_eq!(pinned.as_deref(), Some(destination.as_path()));
        assert_eq!(std::fs::read_to_string(&destination).unwrap(), body);

        // `--context b` rewrites only the copy.
        prepare_kubeconfig_at(
            &KubePin {
                source: Some(source.clone()),
                current: Some("a".into()),
                context: Some("b".into()),
            },
            &destination,
        )
        .unwrap();
        assert_eq!(
            kubeconfig::inspect(&destination)
                .unwrap()
                .current_context
                .as_deref(),
            Some("b")
        );

        // A later switch, as `knife kube use` does it, edits the copy.
        kubeconfig::set_current_context(&destination, "a").unwrap();
        kubeconfig::set_namespace(&destination, "lsafjalj").unwrap();
        assert_eq!(std::fs::read_to_string(&source).unwrap(), body);

        // An alias without a kubeconfig pins nothing.
        assert!(
            prepare_kubeconfig_at(
                &KubePin {
                    source: None,
                    current: None,
                    context: None
                },
                &destination
            )
            .unwrap()
            .is_none()
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn explicit_non_sso_profile_still_resolves() {
        let dir = std::env::temp_dir().join(format!("knife-login-static-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("grab-stg.conf");
        std::fs::write(
            &config,
            "[profile grab-stg-static]\nregion = ap-southeast-1\n",
        )
        .unwrap();
        let aliases = vec![Alias {
            name: "grab-stg".into(),
            aws_config: Some(config.clone()),
            kubeconfig: None,
        }];

        // Not an SSO profile, so the picker/completer list leaves it out.
        assert!(crate::aws_profiles::sso_profiles_by_alias(&aliases).is_empty());

        let rows = explicit_profiles_in(&aliases, "grab-stg-static");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].alias, "grab-stg");
        assert_eq!(rows[0].region.as_deref(), Some("ap-southeast-1"));
        assert!(explicit_profiles_in(&aliases, "missing").is_empty());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unknown_query_is_not_guessed() {
        let profiles = vec![profile("grab-stg", "grab-stg-mesh")];
        assert_eq!(
            match_target("nope", &profiles, &aliases(&["grab-stg"]), None),
            Match::Nothing
        );
    }
}
