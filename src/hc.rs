//! Optional [hc](https://herdr.dev) backend.
//!
//! `hc` (herdr-core) keeps programs alive in persistent terminals and can
//! attach another terminal to them. Knife only uses it when asked with
//! `--hc`; the existing `exec $SHELL` sessions keep working without it.

use serde::Deserialize;
use std::{
    collections::BTreeMap,
    env,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Output},
    thread,
    time::Duration,
};

const MANAGED_LABEL: &str = "knife.managed";

#[derive(Debug, Clone, Deserialize)]
pub struct Terminal {
    pub address: String,
    #[serde(default)]
    pub cwd: Option<String>,
    pub state: String,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub created_ms: Option<u64>,
}

impl Terminal {
    pub fn label(&self, key: &str) -> Option<&str> {
        self.labels.get(key).map(String::as_str)
    }

    pub fn is_live(&self) -> bool {
        self.state == "live"
    }
}

#[derive(Deserialize)]
struct ListResult {
    terminals: Vec<Terminal>,
}

#[derive(Deserialize)]
struct RunResult {
    address: String,
}

pub struct Start<'a> {
    pub name: &'a str,
    pub cwd: &'a Path,
    pub labels: &'a BTreeMap<String, String>,
    pub env: &'a [(String, String)],
    pub remove_env: &'a [&'a str],
    pub shell: &'a str,
}

/// Whether an `hc` binary is available.
pub fn available() -> bool {
    Command::new("hc")
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Whether this session's hc core socket exists. Used to avoid starting a core
/// just because `knife session ls` ran.
pub fn server_running() -> bool {
    if let Some(socket) = env::var_os("HC_SOCKET") {
        return PathBuf::from(socket).exists();
    }
    let session = env::var("HC_SESSION").unwrap_or_else(|_| "default".to_string());
    let state_dir = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")));
    state_dir
        .map(|dir| {
            dir.join("herdr-core")
                .join(&session)
                .join(format!("{session}.sock"))
                .exists()
        })
        .unwrap_or(false)
}

/// Knife-managed hc terminals. Returns full records (including labels and pids)
/// by asking `hc get` for each terminal listed by `hc ls`.
pub fn list_knife() -> Result<Vec<Terminal>, Box<dyn std::error::Error>> {
    let output = Command::new("hc")
        .args(["ls", "--json", "--label"])
        .arg(format!("{MANAGED_LABEL}=1"))
        .output()?;
    ensure_success("hc ls", &output)?;
    let list: ListResult = serde_json::from_slice(&output.stdout)?;

    Ok(list
        .terminals
        .into_iter()
        .map(|summary| get(&summary.address).unwrap_or(summary))
        .collect())
}

pub fn get(target: &str) -> Result<Terminal, Box<dyn std::error::Error>> {
    let output = Command::new("hc")
        .args(["get", "--json", target])
        .output()?;
    ensure_success("hc get", &output)?;
    Ok(serde_json::from_slice(&output.stdout)?)
}

/// Start a detached hc terminal with the session env pinned.
pub fn start(start: &Start<'_>) -> Result<Terminal, Box<dyn std::error::Error>> {
    let mut command = Command::new("hc");
    command.args([
        "run",
        "--bg",
        "--json",
        "--rm",
        "--outlive-parent",
        "--no-notify",
        "--name",
        start.name,
        "--cwd",
    ]);
    command.arg(start.cwd);
    for (key, value) in start.labels {
        command.arg("--label").arg(format!("{key}={value}"));
    }

    // `hc run` has no --env flag. `env` gives the terminal the exact pin
    // without shell escaping, and `-u` clears inherited credentials.
    command.arg("--").arg("env");
    for key in start.remove_env {
        command.arg("-u").arg(key);
    }
    for (key, value) in start.env {
        command.arg(format!("{key}={value}"));
    }
    command.arg(start.shell);

    let output = command.output()?;
    ensure_success("hc run", &output)?;
    let run: RunResult = serde_json::from_slice(&output.stdout)?;

    // The terminal is live before `run` returns, but pid/labels can lag by a
    // moment. Poll briefly so the session record has a real pid.
    let mut last = None;
    for _ in 0..20 {
        match get(&run.address) {
            Ok(terminal) if terminal.pid.is_some() => return Ok(terminal),
            Ok(terminal) => last = Some(terminal),
            Err(_) => last = None,
        }
        thread::sleep(Duration::from_millis(25));
    }

    last.ok_or_else(|| format!("hc started {} but it did not become readable", run.address).into())
}

/// Replace this process with `hc attach`. Only returns on failure.
pub fn attach(target: &str) -> std::io::Error {
    Command::new("hc").arg("attach").arg(target).exec()
}

fn ensure_success(command: &str, output: &Output) -> Result<(), Box<dyn std::error::Error>> {
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let detail = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    Err(format!("{command} failed: {detail}").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_results_parse_compact_and_full_shapes() {
        let summary: ListResult = serde_json::from_str(
            r#"{"terminals":[{"address":"t1","agent":"zsh","cwd":"/tmp","name":"knife-1","state":"live","turn":0}]}"#,
        )
        .unwrap();
        assert_eq!(summary.terminals[0].address, "t1");
        assert!(summary.terminals[0].labels.is_empty());

        let full: Terminal = serde_json::from_str(
            r#"{"address":"t1","argv":["zsh"],"cols":80,"created_ms":123,"cwd":"/tmp","labels":{"knife.managed":"1","knife.alias":"grab-stg"},"name":"knife-1","pid":42,"rows":24,"screen":"exact","state":"live","status":null,"title":""}"#,
        )
        .unwrap();
        assert_eq!(full.pid, Some(42));
        assert_eq!(full.label("knife.alias"), Some("grab-stg"));
        assert!(full.is_live());
    }

    #[test]
    fn run_result_parses() {
        let run: RunResult =
            serde_json::from_str(r#"{"address":"t7","name":"knife-1","state":"live"}"#).unwrap();
        assert_eq!(run.address, "t7");
    }
}
