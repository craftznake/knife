//! Registry of live knife-pinned AWS sessions.
//!
//! `knife aws login` writes one JSON file per pinned shell into
//! `~/.knife/sessions/<id>.json` and then `exec`s the shell (see
//! [`crate::commands::aws::login::handler`]). Because the knife process is
//! replaced by the shell, the entry cannot be removed on exit; [`list`]
//! therefore prunes entries whose PID is no longer alive.

use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

/// A shell that has an AWS profile and its alias context pinned to it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub pid: u32,
    /// `hc` terminal address when this session was started with `--hc`.
    #[serde(default)]
    pub hc_terminal: Option<String>,
    pub profile: String,
    /// Alias whose split AWS/kube files are pinned in this shell.
    #[serde(default)]
    pub alias: Option<String>,
    /// `AWS_CONFIG_FILE` pinned in this shell.
    #[serde(default)]
    pub aws_config: Option<String>,
    /// `KUBECONFIG` pinned in this shell.
    #[serde(default)]
    pub kubeconfig: Option<String>,
    /// Kubernetes context pinned in this shell, if known.
    #[serde(default)]
    pub kube_context: Option<String>,
    pub region: Option<String>,
    pub tty: Option<String>,
    pub tmux_pane: Option<String>,
    pub cwd: Option<String>,
    pub started_at: u64,
}

/// Environment removed from every pinned shell before the alias profile wins.
pub const PINNED_ENV_REMOVE: &[&str] = &[
    "AWS_DEFAULT_PROFILE",
    "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "AWS_SECURITY_TOKEN",
    "AWS_CREDENTIAL_EXPIRATION",
    "AWS_DEFAULT_REGION",
    "AWS_REGION",
    "KNIFE_ALIAS",
];

/// Variables that must be cleared when this session does not define them.
pub fn pinned_env_remove(session: &Session) -> Vec<&'static str> {
    let mut keys = PINNED_ENV_REMOVE.to_vec();
    if session.aws_config.is_none() {
        keys.push("AWS_CONFIG_FILE");
    }
    if session.kubeconfig.is_none() {
        keys.push("KUBECONFIG");
    }
    keys
}

/// Environment that defines a pinned shell. Shared by `exec` and `hc` sessions.
pub fn pinned_env(session: &Session) -> Vec<(String, String)> {
    let mut env = vec![
        ("AWS_PROFILE".to_string(), session.profile.clone()),
        ("KNIFE_SESSION_ID".to_string(), session.id.clone()),
    ];
    if let Some(alias) = &session.alias {
        env.push(("KNIFE_ALIAS".to_string(), alias.clone()));
    }
    if let Some(config) = &session.aws_config {
        env.push(("AWS_CONFIG_FILE".to_string(), config.clone()));
    }
    if let Some(kubeconfig) = &session.kubeconfig {
        env.push(("KUBECONFIG".to_string(), kubeconfig.clone()));
    }
    if let Some(region) = &session.region {
        env.push(("AWS_REGION".to_string(), region.clone()));
        env.push(("AWS_DEFAULT_REGION".to_string(), region.clone()));
    }
    env
}

/// Build a session view from an hc terminal's `knife.*` labels.
pub fn from_hc(terminal: &crate::hc::Terminal) -> Session {
    let label = |key: &str| terminal.label(key).map(str::to_owned);
    Session {
        id: label("knife.session").unwrap_or_else(|| format!("hc-{}", terminal.address)),
        pid: terminal.pid.unwrap_or(0),
        hc_terminal: Some(terminal.address.clone()),
        profile: label("knife.profile").unwrap_or_else(|| "-".to_string()),
        alias: label("knife.alias"),
        aws_config: label("knife.aws_config"),
        kubeconfig: label("knife.kubeconfig"),
        kube_context: label("knife.context"),
        region: label("knife.region"),
        tty: None,
        tmux_pane: None,
        cwd: terminal.cwd.clone().or_else(|| label("knife.cwd")),
        started_at: terminal.created_ms.map(|ms| ms / 1000).unwrap_or_else(now),
    }
}

/// `~/.knife`, created on demand.
pub fn config_dir() -> std::io::Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .ok_or_else(|| std::io::Error::other("HOME environment variable not set"))?;
    let dir = PathBuf::from(home).join(".knife");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn sessions_dir() -> Option<PathBuf> {
    config_dir().ok().map(|dir| dir.join("sessions"))
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default()
}

/// Session id for the pane we are about to pin. The id is the PID of the
/// process that will become the shell, which keeps ids unique per pane.
pub fn new_id() -> String {
    std::process::id().to_string()
}

/// Id of the session this process runs inside, if the env was pinned by knife.
pub fn current_id() -> Option<String> {
    std::env::var("KNIFE_SESSION_ID")
        .ok()
        .filter(|id| !id.is_empty())
}

pub fn record(session: &Session) -> std::io::Result<()> {
    let Some(dir) = sessions_dir() else {
        return Ok(());
    };
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.json", session.id));
    let body = serde_json::to_vec_pretty(session).map_err(std::io::Error::other)?;
    crate::fsutil::write_private(&path, &body)
}

/// Per-session kubeconfig used when `--context` pins a different context.
pub fn kubeconfig_path(id: &str) -> Option<PathBuf> {
    sessions_dir().map(|dir| dir.join(format!("{id}.kubeconfig")))
}

pub fn remove(id: &str) {
    if let Some(dir) = sessions_dir() {
        let path = dir.join(format!("{id}.json"));
        if let Ok(body) = fs::read_to_string(&path)
            && let Ok(session) = serde_json::from_str::<Session>(&body)
        {
            remove_private_kubeconfig(&session, &dir);
        }
        let _ = fs::remove_file(path);
        if let Some(kubeconfig) = kubeconfig_path(id) {
            let _ = fs::remove_file(kubeconfig);
        }
    }
}

fn remove_private_kubeconfig(session: &Session, sessions_dir: &std::path::Path) {
    let Some(kubeconfig) = session.kubeconfig.as_deref() else {
        return;
    };
    let path = PathBuf::from(kubeconfig);
    // Only remove copies we created in the session directory. Never touch the
    // alias kubeconfig itself.
    if path.parent() == Some(sessions_dir) {
        let _ = fs::remove_file(path);
    }
}

fn alive_pid(pid: u32) -> bool {
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid as i32), None).is_ok()
}

fn alive(session: &Session) -> bool {
    // An hc terminal can survive a core restart with a new pid, so ask hc
    // first when the session has an address. If the core is not running,
    // fall back to the pid so a stopped core does not erase its records.
    if let Some(target) = &session.hc_terminal
        && crate::hc::server_running()
    {
        return crate::hc::get(target)
            .map(|terminal| terminal.is_live())
            .unwrap_or(false);
    }
    alive_pid(session.pid)
}

/// Live sessions, oldest first. Dead entries are pruned as a side effect.
pub fn list() -> Vec<Session> {
    let Some(dir) = sessions_dir() else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };

    let mut sessions = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let session = fs::read_to_string(&path)
            .ok()
            .and_then(|body| serde_json::from_str::<Session>(&body).ok());
        match session {
            Some(session) if alive(&session) => sessions.push(session),
            other => {
                if let Some(session) = other {
                    remove_private_kubeconfig(&session, &dir);
                }
                let _ = fs::remove_file(&path);
            }
        }
    }
    sessions.sort_by_key(|session| session.started_at);
    sessions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hc_terminal() -> crate::hc::Terminal {
        serde_json::from_str(
            r#"{"address":"t7","cwd":"/work","created_ms":1700000000000,"pid":42,"state":"live","labels":{"knife.managed":"1","knife.session":"99","knife.profile":"grab-stg-mesh","knife.alias":"grab-stg","knife.region":"ap-southeast-1","knife.context":"ctx","knife.aws_config":"/aws.conf","knife.kubeconfig":"/kube.yaml"}}"#,
        )
        .unwrap()
    }

    #[test]
    fn hc_terminal_maps_to_session() {
        let session = from_hc(&hc_terminal());
        assert_eq!(session.id, "99");
        assert_eq!(session.pid, 42);
        assert_eq!(session.hc_terminal.as_deref(), Some("t7"));
        assert_eq!(session.profile, "grab-stg-mesh");
        assert_eq!(session.alias.as_deref(), Some("grab-stg"));
        assert_eq!(session.region.as_deref(), Some("ap-southeast-1"));
        assert_eq!(session.kube_context.as_deref(), Some("ctx"));
        assert_eq!(session.aws_config.as_deref(), Some("/aws.conf"));
        assert_eq!(session.kubeconfig.as_deref(), Some("/kube.yaml"));
        assert_eq!(session.cwd.as_deref(), Some("/work"));
        assert_eq!(session.started_at, 1700000000);
    }

    #[test]
    fn pinned_env_sets_session_context() {
        let session = from_hc(&hc_terminal());
        let env = pinned_env(&session);
        assert!(env.contains(&("AWS_PROFILE".to_string(), "grab-stg-mesh".to_string())));
        assert!(env.contains(&("KUBECONFIG".to_string(), "/kube.yaml".to_string())));
        assert!(env.contains(&("AWS_REGION".to_string(), "ap-southeast-1".to_string())));
        assert!(!pinned_env_remove(&session).contains(&"AWS_CONFIG_FILE"));
        assert!(!pinned_env_remove(&session).contains(&"KUBECONFIG"));

        let mut without_files = session;
        without_files.aws_config = None;
        without_files.kubeconfig = None;
        let removes = pinned_env_remove(&without_files);
        assert!(removes.contains(&"AWS_CONFIG_FILE"));
        assert!(removes.contains(&"KUBECONFIG"));
    }
}
