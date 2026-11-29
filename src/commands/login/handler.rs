use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{self, Command},
};

use crate::{
    aliases::{self},
    aws_profiles,
    commands::login::arg::LoginCommand,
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

        let resolved = aws_profiles::resolve_profile(self.target.as_deref())?;
        let alias = resolved.alias;
        let profile = resolved.name;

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

        let kube = kubeconfig::resolve_kube(&alias, self.context.as_deref())?;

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

fn prepare_kubeconfig(session_id: &str, kube: &kubeconfig::KubePin) -> Result<Option<PathBuf>> {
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
fn prepare_kubeconfig_at(
    kube: &kubeconfig::KubePin,
    destination: &Path,
) -> Result<Option<PathBuf>> {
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
    use crate::kubeconfig::KubePin;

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
}
