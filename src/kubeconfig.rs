//! Minimal kubeconfig inspection and context mutations.

use serde_yaml::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

use crate::fsutil;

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
    crate::aliases::kube_dir().join("config")
}

pub fn inspect(path: &Path) -> Result<KubeConfig, Box<dyn std::error::Error>> {
    let body = fs::read_to_string(path)
        .map_err(|err| format!("failed to read kubeconfig {}: {err}", path.display()))?;
    inspect_str(&body)
}

fn inspect_str(body: &str) -> Result<KubeConfig, Box<dyn std::error::Error>> {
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
pub fn write_with_context(
    source: &Path,
    destination: &Path,
    context: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let body = fs::read_to_string(source)
        .map_err(|err| format!("failed to read kubeconfig {}: {err}", source.display()))?;
    let rendered = render_with_context(&body, source, context)?;
    fsutil::write_private(destination, rendered.as_bytes())?;
    Ok(())
}

/// Switch an existing kubeconfig to `context`.
pub fn set_current_context(path: &Path, context: &str) -> Result<(), Box<dyn std::error::Error>> {
    let body = fs::read_to_string(path)
        .map_err(|err| format!("failed to read kubeconfig {}: {err}", path.display()))?;
    let rendered = render_with_context(&body, path, context)?;
    fsutil::write_private(path, rendered.as_bytes())?;
    Ok(())
}

/// Set the namespace on the current context.
pub fn set_namespace(path: &Path, namespace: &str) -> Result<(), Box<dyn std::error::Error>> {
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

fn render_with_context(
    body: &str,
    source: &Path,
    context: &str,
) -> Result<String, Box<dyn std::error::Error>> {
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
