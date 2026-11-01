use dialoguer::FuzzySelect;
use std::{
    collections::BTreeMap,
    ffi::CStr,
    fs,
    io::{IsTerminal, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{self, Command},
};

use crate::{
    aliases::{self, Alias},
    aws_profiles,
    commands::{Output, aws::login::arg::AwsLoginCommand, utils::setup_ctrlc},
    hc, kubeconfig, sessions,
};

impl AwsLoginCommand {
    pub async fn execute(self, verbose: bool) -> Result<Output, Box<dyn std::error::Error>> {
        let output = Output::new(verbose);
        migrate_legacy_state(&output);

        if self.hc && !hc::available() {
            return Err("`--hc` requires herdr-core's `hc` on PATH".into());
        }
        let use_hc = self.hc;

        if sessions::current_id().is_some() {
            output.stderr(
                "note: already inside a knife session; the new alias replaces it in this pane",
            );
        }

        let requested_alias = self.alias.clone().or(self.alias_positional.clone());
        let profile_arg = self.profile.clone();
        let context_arg = self.context.clone();

        setup_ctrlc(&output);
        let alias = resolve_alias(&output, requested_alias.as_deref(), profile_arg.as_deref())?;
        let config_path = alias.aws_config.clone().ok_or_else(|| {
            format!(
                "alias '{}' has no AWS config file (expected {})",
                alias.name,
                aliases::aws_config_path_for(&alias.name).display()
            )
        })?;

        let profile = match profile_arg {
            Some(profile) => profile,
            None => select_profile(&output, &config_path, &alias.name)?,
        };
        if !aws_profiles::profile_exists(&config_path, &profile) {
            return Err(
                format!("profile '{profile}' not found in {}", config_path.display()).into(),
            );
        }

        let sso_profile = aws_profiles::sso_profiles_from(&config_path)
            .unwrap_or_default()
            .into_iter()
            .find(|candidate| candidate.name == profile);

        let login_url = sso_profile.as_ref().map(|sso| {
            format!(
                "{}#/console?account_id={}&role_name={}",
                sso.start_url, sso.account_id, sso.role_name
            )
        });

        // Only talk to the browser when the cached token is gone or expired.
        match &sso_profile {
            Some(sso) if aws_profiles::sso_token_valid(sso) => {
                output.stderr(&format!(
                    "SSO session for '{profile}' is still valid, skipping `aws sso login`"
                ));
            }
            Some(_) => {
                output.stderr(&format!(
                    "SSO session for '{profile}' is missing or expired, starting login"
                ));
                sso_login(&profile, &config_path)?;
            }
            None => output.stderr(&format!(
                "'{profile}' has no sso_session/sso_start_url in {}, skipping SSO login",
                config_path.display()
            )),
        }

        let region = sso_profile
            .as_ref()
            .and_then(|sso| sso.region.clone())
            .or_else(|| aws_profiles::profile_region_from(&config_path, &profile, verbose))
            .or_else(|| std::env::var("AWS_REGION").ok());

        let kube = resolve_kube(&alias, context_arg.as_deref())?;

        // Scripts, CI and pipes must not block on an interactive shell.
        if self.no_shell || !std::io::stdin().is_terminal() {
            let response = serde_json::json!({
                "alias": alias.name,
                "profile": profile,
                "region": region,
                "aws_config": config_path.display().to_string(),
                "kubeconfig": kube.source.as_ref().map(|path| path.display().to_string()),
                "context": kube.context,
                "_url": login_url,
            });
            output.stdout(&serde_json::to_string_pretty(&response)?);
            return Ok(output);
        }

        let shell = self
            .shell
            .or_else(|| std::env::var("SHELL").ok())
            .filter(|shell| !shell.is_empty())
            .unwrap_or_else(|| "/bin/sh".to_string());

        let session_id = sessions::new_id();
        let kubeconfig = prepare_kubeconfig(&session_id, &kube, context_arg.as_deref())?;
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
            return start_hc_session(&output, session, &shell);
        }

        if let Err(err) = sessions::record(&session) {
            output.stderr(&format!("warning: could not record session: {err}"));
        }

        pin_and_exec(&output, &session, &shell)
    }
}

fn resolve_alias(
    output: &Output,
    requested: Option<&str>,
    profile: Option<&str>,
) -> Result<Alias, Box<dyn std::error::Error>> {
    if let Some(name) = requested {
        return aliases::find(name).ok_or_else(|| {
            format!(
                "alias '{name}' not found under {}; create {} first",
                aliases::aws_alias_dir().display(),
                aliases::aws_config_path_for(name).display()
            )
            .into()
        });
    }

    let aliases = aliases::list();

    // With just a profile, pick the alias file that owns it. This keeps
    // `knife aws login --profile grab-stg-mesh` working from any pane.
    if let Some(profile) = profile {
        let mut matches: Vec<Alias> = aliases
            .iter()
            .filter(|alias| {
                alias
                    .aws_config
                    .as_ref()
                    .is_some_and(|path| aws_profiles::profile_exists(path, profile))
            })
            .cloned()
            .collect();
        if let Some(current) = aliases::current()
            && let Some(index) = matches.iter().position(|alias| alias.name == current.name)
        {
            return Ok(matches.swap_remove(index));
        }
        if matches.len() == 1 {
            return Ok(matches.remove(0));
        }
        if !matches.is_empty() {
            return select_alias(output, matches);
        }
    }

    select_alias(output, aliases)
}

fn select_alias(output: &Output, aliases: Vec<Alias>) -> Result<Alias, Box<dyn std::error::Error>> {
    let mut aliases: Vec<Alias> = aliases
        .into_iter()
        .filter(|alias| alias.has_aws_config())
        .collect();
    if aliases.is_empty() {
        output.stderr(&format!(
            "No AWS alias configs found in {}",
            aliases::aws_alias_dir().display()
        ));
        return Err(format!(
            "No AWS alias configs found in {}",
            aliases::aws_alias_dir().display()
        )
        .into());
    }

    if !std::io::stdin().is_terminal() {
        return Err("interactive alias selection requires a TTY; pass --alias <ALIAS>".into());
    }

    aliases.sort_by_key(|alias| alias.name.clone());
    let default = aliases::current()
        .and_then(|current| aliases.iter().position(|alias| alias.name == current.name))
        .unwrap_or(0);
    let labels: Vec<String> = aliases
        .iter()
        .map(|alias| {
            if alias.has_kubeconfig() {
                format!("{}  (aws + kube)", alias.name)
            } else {
                format!("{}  (aws)", alias.name)
            }
        })
        .collect();
    let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    match FuzzySelect::new()
        .with_prompt("Select AWS alias")
        .items(&label_refs)
        .default(default)
        .interact_opt()
    {
        Ok(Some(index)) => Ok(aliases.swap_remove(index)),
        Ok(None) | Err(_) => {
            output.stderr("\nSelection cancelled");
            process::exit(1);
        }
    }
}

fn select_profile(
    output: &Output,
    config_path: &Path,
    alias: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let mut profiles = aws_profiles::sso_profiles_from(config_path)?;
    if profiles.is_empty() {
        output.stderr(&format!(
            "No AWS SSO profiles found in {}",
            config_path.display()
        ));
        return Err(format!("No AWS SSO profiles found in {}", config_path.display()).into());
    }

    if !std::io::stdin().is_terminal() {
        return Err(
            "interactive profile selection requires a TTY; pass --profile <PROFILE>".into(),
        );
    }

    profiles.sort_by_key(|profile| profile.name.clone());
    let default = std::env::var("AWS_PROFILE")
        .ok()
        .and_then(|current| profiles.iter().position(|profile| profile.name == current))
        .unwrap_or(0);
    let names: Vec<&str> = profiles
        .iter()
        .map(|profile| profile.name.as_str())
        .collect();
    match FuzzySelect::new()
        .with_prompt(format!("Select AWS SSO profile ({alias})"))
        .items(&names)
        .default(default)
        .interact_opt()
    {
        Ok(Some(index)) => Ok(profiles[index].name.clone()),
        Ok(None) | Err(_) => {
            output.stderr("\nSelection cancelled");
            process::exit(1);
        }
    }
}

struct KubePin {
    source: Option<PathBuf>,
    current: Option<String>,
    context: Option<String>,
}

fn resolve_kube(
    alias: &Alias,
    requested: Option<&str>,
) -> Result<KubePin, Box<dyn std::error::Error>> {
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

fn prepare_kubeconfig(
    session_id: &str,
    kube: &KubePin,
    requested: Option<&str>,
) -> Result<Option<PathBuf>, Box<dyn std::error::Error>> {
    let Some(source) = kube.source.as_ref() else {
        return Ok(None);
    };
    let Some(context) = kube.context.as_ref() else {
        return Ok(Some(source.clone()));
    };
    // No explicit context or the alias file already points at it: no copy.
    if requested.is_none() || kube.current.as_deref() == Some(context.as_str()) {
        return Ok(Some(source.clone()));
    }

    let destination =
        sessions::kubeconfig_path(session_id).ok_or_else(|| -> Box<dyn std::error::Error> {
            "could not resolve sessions directory".into()
        })?;
    kubeconfig::write_with_context(source, &destination, context)?;
    Ok(Some(destination))
}

/// `~/.knife/knife.toml` and `~/.knife/shell/shell.*` were the old
/// "last used profile" state, which leaked across panes. Sessions are
/// env-pinned now, so drop the leftovers once, visibly.
fn migrate_legacy_state(output: &Output) {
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
    output
        .stderr("removed legacy ~/.knife state (knife.toml, shell/); sessions are env-pinned now");
}

/// Replace this process with a shell whose env is pinned to the session.
///
/// `exec` (rather than spawn + wait) keeps a single process in the pane, so
/// signals, job control and the shell's exit code behave as if you had
/// started the shell yourself.
fn pin_and_exec(
    output: &Output,
    session: &sessions::Session,
    shell: &str,
) -> Result<Output, Box<dyn std::error::Error>> {
    output.stderr(&format!(
        "knife session {}: alias={} profile={} region={} context={} (exit the shell to leave)",
        session.id,
        session.alias.as_deref().unwrap_or("-"),
        session.profile,
        session.region.as_deref().unwrap_or("-"),
        session.kube_context.as_deref().unwrap_or("-"),
    ));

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
fn start_hc_session(
    output: &Output,
    mut session: sessions::Session,
    shell: &str,
) -> Result<Output, Box<dyn std::error::Error>> {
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
            return Err(err);
        }
    };

    session.hc_terminal = Some(terminal.address.clone());
    if let Some(pid) = terminal.pid {
        session.pid = pid;
    }
    if let Err(err) = sessions::record(&session) {
        output.stderr(&format!("warning: could not record session: {err}"));
    }

    output.stderr(&format!(
        "knife session {}: alias={} profile={} region={} context={} hc={} (ctrl+\\ detaches; `knife session switch {}` reattaches)",
        session.id,
        session.alias.as_deref().unwrap_or("-"),
        session.profile,
        session.region.as_deref().unwrap_or("-"),
        session.kube_context.as_deref().unwrap_or("-"),
        terminal.address,
        session.id,
    ));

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

fn sso_login(profile: &str, config_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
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

fn tty_name() -> Option<String> {
    // SAFETY: `ttyname` returns a pointer to a static, NUL-terminated buffer
    // or NULL when stdin is not a terminal.
    unsafe {
        let ptr = libc::ttyname(0);
        if ptr.is_null() {
            return None;
        }
        Some(CStr::from_ptr(ptr).to_string_lossy().into_owned())
    }
}
