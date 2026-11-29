//! Minimal kubeconfig inspection and context mutations.

use serde_yaml::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

use crate::{
    aliases::{self, Alias},
    error::{KnifeError, Result},
    fsutil,
};

#[derive(Debug, Clone, Default)]
pub struct KubeConfig {
    pub current_context: Option<String>,
    pub namespace: Option<String>,
    pub contexts: Vec<String>,
}

impl KubeConfig {
    pub fn has_context(&self, name: &str) -> bool {
        self.contexts.iter().any(|context| context == name)
    }

    /// Resolve a full context or its short last component (`.../cluster/foo`).
    /// Returns `None` when there is no match or the short name is ambiguous.
    pub fn resolve_context(&self, requested: &str) -> Option<&str> {
        if let Some(context) = self
            .contexts
            .iter()
            .find(|context| context.as_str() == requested)
        {
            return Some(context);
        }
        let mut matches = self
            .contexts
            .iter()
            .filter(|context| short_context(context) == requested);
        let first = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        Some(first)
    }
}

/// The last component of an EKS context ARN.
pub fn short_context(context: &str) -> &str {
    context.rsplit('/').next().unwrap_or(context)
}

/// AWS account embedded in an EKS context ARN.
pub fn context_account_id(context: &str) -> Option<&str> {
    crate::aws_profiles::account_from_arn(context)
}

/// Keep contexts that belong to `account`. Contexts without an ARN account
/// (for example a local `kind` context) are kept because they are not tied to
/// an AWS account.
pub fn context_matches_account(context: &str, account: Option<&str>) -> bool {
    account.is_none_or(|account| {
        context_account_id(context).is_none_or(|context_account| context_account == account)
    })
}

/// Filter a context list to the active AWS account.
pub fn contexts_for_account<'a>(contexts: &'a [String], account: Option<&str>) -> Vec<&'a String> {
    contexts
        .iter()
        .filter(|context| context_matches_account(context, account))
        .collect()
}

/// Shell completion for kube contexts in the active AWS account: short names,
/// with the full ARN as help.
pub fn completer() -> clap_complete::ArgValueCompleter {
    clap_complete::ArgValueCompleter::new(|current: &std::ffi::OsStr| {
        use clap_complete::engine::CompletionCandidate;

        let path = active_path();
        let Ok(info) = inspect(&path) else {
            return Vec::new();
        };
        let account = crate::aws_profiles::current_account_id();
        let current = current.to_string_lossy();
        info.contexts
            .iter()
            .filter(|context| context_matches_account(context, account.as_deref()))
            .filter_map(|context| {
                let short = short_context(context);
                if !short.starts_with(current.as_ref()) && !context.starts_with(current.as_ref()) {
                    return None;
                }
                Some(CompletionCandidate::new(short).help(Some(context.clone().into())))
            })
            .collect()
    })
}

/// Kubeconfig knife should operate on.
///
/// `KUBECONFIG` wins, then the kubeconfig of the alias pinned in this shell,
/// then the standard `~/.kube/config`.
pub fn active_path() -> PathBuf {
    if let Some(value) = env::var_os("KUBECONFIG") {
        let paths: Vec<PathBuf> = env::split_paths(&value).collect();
        if let Some(path) = paths.iter().find(|path| path.is_file()) {
            return path.clone();
        }
        if let Some(path) = paths.into_iter().next() {
            return path;
        }
    }
    if let Some(alias) = crate::aliases::current()
        && let Some(path) = alias.kubeconfig
    {
        return path;
    }
    crate::paths::kube_dir().join("config")
}

pub fn inspect(path: &Path) -> Result<KubeConfig> {
    let body = fs::read_to_string(path)
        .map_err(|err| format!("failed to read kubeconfig {}: {err}", path.display()))?;
    inspect_str(&body)
}

fn inspect_str(body: &str) -> Result<KubeConfig> {
    let value: Value = serde_yaml::from_str(body)?;

    let current_context = value
        .get("current-context")
        .and_then(Value::as_str)
        .map(str::to_owned);

    let mut contexts = value
        .get("contexts")
        .and_then(Value::as_sequence)
        .map(|contexts| {
            contexts
                .iter()
                .filter_map(|context| context.get("name").and_then(Value::as_str))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    contexts.sort();

    let namespace = current_context
        .as_deref()
        .and_then(|current| context_namespace(&value, current));

    Ok(KubeConfig {
        current_context,
        namespace,
        contexts,
    })
}

fn context_namespace(value: &Value, context: &str) -> Option<String> {
    value
        .get("contexts")
        .and_then(Value::as_sequence)?
        .iter()
        .find(|entry| entry.get("name").and_then(Value::as_str) == Some(context))?
        .get("context")?
        .get("namespace")?
        .as_str()
        .map(str::to_owned)
}

/// Copy `source` to `destination` with `current-context` replaced.
///
/// Used for `--context`: the alias kubeconfig stays untouched, so two panes can
/// stay on different clusters from the same alias.
pub fn write_with_context(source: &Path, destination: &Path, context: &str) -> Result<()> {
    let body = fs::read_to_string(source)
        .map_err(|err| format!("failed to read kubeconfig {}: {err}", source.display()))?;
    let rendered = render_with_context(&body, source, context)?;
    fsutil::write_private(destination, rendered.as_bytes())?;
    Ok(())
}

/// Switch an existing kubeconfig to `context`.
pub fn set_current_context(path: &Path, context: &str) -> Result<()> {
    let body = fs::read_to_string(path)
        .map_err(|err| format!("failed to read kubeconfig {}: {err}", path.display()))?;
    let rendered = render_with_context(&body, path, context)?;
    fsutil::write_private(path, rendered.as_bytes())?;
    Ok(())
}

/// Set the namespace on the current context.
pub fn set_namespace(path: &Path, namespace: &str) -> Result<()> {
    let body = fs::read_to_string(path)
        .map_err(|err| format!("failed to read kubeconfig {}: {err}", path.display()))?;
    let mut value: Value = serde_yaml::from_str(&body)?;

    let current = value
        .get("current-context")
        .and_then(Value::as_str)
        .ok_or("kubeconfig has no current-context")?
        .to_string();

    let contexts = value
        .get_mut("contexts")
        .and_then(Value::as_sequence_mut)
        .ok_or("kubeconfig has no contexts")?;
    let entry = contexts
        .iter_mut()
        .find(|entry| entry.get("name").and_then(Value::as_str) == Some(current.as_str()))
        .ok_or_else(|| format!("current context '{current}' not found in contexts"))?;
    let entry = entry
        .as_mapping_mut()
        .ok_or("kubeconfig context entry is not a mapping")?;
    let context = entry
        .entry(Value::String("context".to_string()))
        .or_insert_with(|| Value::Mapping(Default::default()));
    let context = context
        .as_mapping_mut()
        .ok_or("kubeconfig context value is not a mapping")?;
    context.insert(
        Value::String("namespace".to_string()),
        Value::String(namespace.to_string()),
    );

    let rendered = serde_yaml::to_string(&value)?;
    fsutil::write_private(path, rendered.as_bytes())?;
    Ok(())
}

/// An EKS cluster, parsed from a context name like
/// `arn:aws:eks:<region>:<account>:cluster/<name>`.
#[derive(Debug, PartialEq, Eq)]
pub struct EksCluster<'a> {
    pub region: &'a str,
    pub account: &'a str,
    pub name: &'a str,
}

/// `None` for contexts that are not EKS ARNs (kind, minikube, ...).
pub fn parse_eks_context(context: &str) -> Option<EksCluster<'_>> {
    let mut parts = context.splitn(6, ':');
    let (arn, _partition, service, region, account, resource) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    );
    let name = resource.strip_prefix("cluster/")?;
    (arn == "arn"
        && service == "eks"
        && !region.is_empty()
        && !account.is_empty()
        && !name.is_empty())
    .then_some(EksCluster {
        region,
        account,
        name,
    })
}

pub fn refresh_eks_entry(path: &Path, context: &str) -> Result<()> {
    let cluster = parse_eks_context(context)
        .ok_or_else(|| format!("'{}' is not an EKS context", short_context(context)))?;

    let output = std::process::Command::new("aws")
        .args([
            "eks",
            "update-kubeconfig",
            "--name",
            cluster.name,
            "--region",
            cluster.region,
            "--kubeconfig",
        ])
        .arg(path)
        .output()
        .map_err(|source| KnifeError::External {
            program: "aws",
            detail: source.to_string(),
        })?;
    if !output.status.success() {
        return Err(KnifeError::External {
            program: "aws eks update-kubeconfig",
            detail: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    Ok(())
}

fn render_with_context(body: &str, source: &Path, context: &str) -> Result<String> {
    let mut value: Value = serde_yaml::from_str(body)?;

    let contexts = value
        .get("contexts")
        .and_then(Value::as_sequence)
        .cloned()
        .unwrap_or_default();
    let exists = contexts
        .iter()
        .any(|entry| entry.get("name").and_then(Value::as_str) == Some(context));
    if !exists {
        let available = contexts
            .iter()
            .filter_map(|entry| entry.get("name").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "context '{context}' not found in {} (available: {available})",
            source.display()
        )
        .into());
    }

    let Value::Mapping(ref mut map) = value else {
        return Err(format!("kubeconfig {} is not a mapping", source.display()).into());
    };
    map.insert(
        Value::String("current-context".to_string()),
        Value::String(context.to_string()),
    );

    Ok(serde_yaml::to_string(&value)?)
}

pub struct KubePin {
    pub source: Option<PathBuf>,
    pub current: Option<String>,
    pub context: Option<String>,
}

pub fn resolve_kube(alias: &Alias, requested: Option<&str>) -> Result<KubePin> {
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

    let info = inspect(&source)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
apiVersion: v1
kind: Config
current-context: stg-a
contexts:
- name: stg-a
  context:
    cluster: a
    user: a
    namespace: ns-a
- name: stg-b
  context:
    cluster: b
    user: b
clusters: []
users: []
"#;

    #[test]
    fn inspect_lists_contexts_current_and_namespace() {
        let info = inspect_str(SAMPLE).unwrap();
        assert_eq!(info.current_context.as_deref(), Some("stg-a"));
        assert_eq!(info.namespace.as_deref(), Some("ns-a"));
        assert_eq!(info.contexts, vec!["stg-a", "stg-b"]);
        assert!(info.has_context("stg-b"));
        assert!(!info.has_context("prd"));
    }

    #[test]
    fn context_copy_changes_only_current_context() {
        let root = std::env::temp_dir().join(format!("knife-kube-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source.yaml");
        let destination = root.join("session.kubeconfig");
        fs::write(&source, SAMPLE).unwrap();

        write_with_context(&source, &destination, "stg-b").unwrap();
        let source_info = inspect(&source).unwrap();
        let destination_info = inspect(&destination).unwrap();
        assert_eq!(source_info.current_context.as_deref(), Some("stg-a"));
        assert_eq!(destination_info.current_context.as_deref(), Some("stg-b"));
        assert_eq!(destination_info.namespace, None);
        assert_eq!(destination_info.contexts, source_info.contexts);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn set_current_context_updates_existing_file() {
        let root = std::env::temp_dir().join(format!("knife-kube-use-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("config");
        fs::write(&path, SAMPLE).unwrap();

        set_current_context(&path, "stg-b").unwrap();
        assert_eq!(
            inspect(&path).unwrap().current_context.as_deref(),
            Some("stg-b")
        );

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn set_namespace_updates_current_context() {
        let root = std::env::temp_dir().join(format!("knife-kube-ns-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("config");
        fs::write(&path, SAMPLE).unwrap();

        set_namespace(&path, "new-ns").unwrap();
        assert_eq!(inspect(&path).unwrap().namespace.as_deref(), Some("new-ns"));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn short_context_is_the_last_arn_component() {
        let context = "arn:aws:eks:ap-southeast-1:145023102554:cluster/stg-gt-mesh-eks-007";
        assert_eq!(short_context(context), "stg-gt-mesh-eks-007");
        assert_eq!(short_context("plain-context"), "plain-context");
    }

    #[test]
    fn resolve_context_accepts_full_and_short_names() {
        let full = "arn:aws:eks:ap-southeast-1:145023102554:cluster/stg-gt-mesh-eks-007";
        let info = KubeConfig {
            current_context: None,
            namespace: None,
            contexts: vec![full.to_string()],
        };
        assert_eq!(info.resolve_context(full), Some(full));
        assert_eq!(info.resolve_context("stg-gt-mesh-eks-007"), Some(full));
        assert_eq!(info.resolve_context("missing"), None);
    }

    #[test]
    fn resolve_context_rejects_ambiguous_short_names() {
        let info = KubeConfig {
            current_context: None,
            namespace: None,
            contexts: vec![
                "arn:aws:eks:ap-southeast-1:111111111111:cluster/same".to_string(),
                "arn:aws:eks:ap-southeast-1:222222222222:cluster/same".to_string(),
            ],
        };
        assert_eq!(info.resolve_context("same"), None);
    }

    #[test]
    fn contexts_filter_to_the_active_account_but_keep_local_contexts() {
        let contexts = vec![
            "arn:aws:eks:ap-southeast-1:111111111111:cluster/mesh-1".to_string(),
            "arn:aws:eks:ap-southeast-1:222222222222:cluster/mesh-2".to_string(),
            "kind-local".to_string(),
        ];
        let filtered = contexts_for_account(&contexts, Some("111111111111"));
        assert_eq!(filtered, vec![&contexts[0], &contexts[2]]);

        let unfiltered = contexts_for_account(&contexts, None);
        assert_eq!(unfiltered, vec![&contexts[0], &contexts[1], &contexts[2]]);
    }

    #[test]
    fn context_account_id_reads_the_eks_arn_account() {
        assert_eq!(
            context_account_id(
                "arn:aws:eks:ap-southeast-1:145023102554:cluster/stg-gt-mesh-eks-007"
            ),
            Some("145023102554")
        );
        assert_eq!(context_account_id("plain-context"), None);
    }

    #[test]
    fn unknown_context_is_rejected() {
        let root = std::env::temp_dir().join(format!("knife-kube-bad-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source.yaml");
        let destination = root.join("session.kubeconfig");
        fs::write(&source, SAMPLE).unwrap();
        let err = write_with_context(&source, &destination, "nope").unwrap_err();
        assert!(err.to_string().contains("not found"));
        assert!(!destination.exists());
        let _ = fs::remove_dir_all(root);
    }
}
