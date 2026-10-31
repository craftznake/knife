//! Alias discovery for split AWS and kubeconfig files.
//!
//! An alias is one environment (for example `grab-stg`). Its AWS profiles live
//! in `~/.aws/conf.d/<alias>.conf` and its clusters live in
//! `~/.kube/conf.d/<alias>.yaml`. That layout is the registry: adding a file
//! registers an alias.

use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone)]
pub struct Alias {
    pub name: String,
    /// `~/.aws/conf.d/<name>.conf` when the file exists.
    pub aws_config: Option<PathBuf>,
    /// `~/.kube/conf.d/<name>.yaml` or `.yml` when the file exists.
    pub kubeconfig: Option<PathBuf>,
}

impl Alias {
    pub fn has_aws_config(&self) -> bool {
        self.aws_config.is_some()
    }

    pub fn has_kubeconfig(&self) -> bool {
        self.kubeconfig.is_some()
    }
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

pub fn aws_dir() -> PathBuf {
    env_path("KNIFE_AWS_DIR")
        .or_else(|| env_path("AWS_DIR"))
        .or_else(|| home_dir().map(|home| home.join(".aws")))
        .unwrap_or_else(|| PathBuf::from(".aws"))
}

pub fn kube_dir() -> PathBuf {
    env_path("KNIFE_KUBE_DIR")
        .or_else(|| home_dir().map(|home| home.join(".kube")))
        .unwrap_or_else(|| PathBuf::from(".kube"))
}

pub fn aws_alias_dir() -> PathBuf {
    env_path("KNIFE_AWS_ALIAS_DIR").unwrap_or_else(|| aws_dir().join("conf.d"))
}

pub fn kube_alias_dir() -> PathBuf {
    env_path("KNIFE_KUBE_ALIAS_DIR").unwrap_or_else(|| kube_dir().join("conf.d"))
}

pub fn aws_config_path_for(name: &str) -> PathBuf {
    aws_alias_dir().join(format!("{name}.conf"))
}

pub fn kubeconfig_path_for(name: &str) -> PathBuf {
    kube_alias_dir().join(format!("{name}.yaml"))
}

/// Alias names are also file stems. Keep them path-safe.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\0'])
}

fn file_stem(path: &Path) -> Option<String> {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| valid_name(stem))
        .map(str::to_owned)
}

/// All registered aliases, sorted by name.
///
/// The result is the union of AWS config files and kubeconfig files so a
/// kube-only alias still shows up. If no split files exist, the legacy
/// `~/.aws/config` is exposed as the implicit `default` alias.
pub fn list() -> Vec<Alias> {
    list_from(&aws_alias_dir(), &kube_alias_dir())
}

fn list_from(aws_dir: &Path, kube_dir: &Path) -> Vec<Alias> {
    let mut names = BTreeSet::new();

    if let Ok(entries) = fs::read_dir(aws_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("conf")
                && let Some(name) = file_stem(&path)
            {
                names.insert(name);
            }
        }
    }

    if let Ok(entries) = fs::read_dir(kube_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("yaml" | "yml")
            ) && let Some(name) = file_stem(&path)
            {
                names.insert(name);
            }
        }
    }

    let mut aliases: Vec<Alias> = names
        .into_iter()
        .map(|name| alias_from_dirs(&name, aws_dir, kube_dir))
        .collect();

    if aliases.is_empty()
        && let Some(alias) = legacy_alias()
    {
        aliases.push(alias);
    }
    aliases
}

fn alias_from_dirs(name: &str, aws_dir: &Path, kube_dir: &Path) -> Alias {
    let aws_config = [aws_dir.join(format!("{name}.conf"))]
        .into_iter()
        .find(|path| path.is_file());
    let kubeconfig = [
        kube_dir.join(format!("{name}.yaml")),
        kube_dir.join(format!("{name}.yml")),
    ]
    .into_iter()
    .find(|path| path.is_file());

    Alias {
        name: name.to_owned(),
        aws_config,
        kubeconfig,
    }
}

fn legacy_alias() -> Option<Alias> {
    let config = env_path("AWS_CONFIG_FILE").unwrap_or_else(|| aws_dir().join("config"));
    config.is_file().then(|| Alias {
        name: "default".to_string(),
        aws_config: Some(config),
        kubeconfig: None,
    })
}

pub fn find(name: &str) -> Option<Alias> {
    let name = name.trim();
    if !valid_name(name) {
        return None;
    }
    let alias = alias_from_dirs(name, &aws_alias_dir(), &kube_alias_dir());
    if alias.has_aws_config() || alias.has_kubeconfig() {
        return Some(alias);
    }
    if name == "default" {
        return legacy_alias();
    }
    None
}

/// Alias pinned in this shell, if any.
pub fn current() -> Option<Alias> {
    if let Ok(name) = env::var("KNIFE_ALIAS")
        && let Some(alias) = find(&name)
    {
        return Some(alias);
    }

    let config = env::var_os("AWS_CONFIG_FILE").map(PathBuf::from)?;
    let name = file_stem(&config)?;
    find(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alias_names_are_path_safe() {
        assert!(valid_name("grab-stg"));
        assert!(valid_name("dr"));
        assert!(!valid_name(""));
        assert!(!valid_name("."));
        assert!(!valid_name(".."));
        assert!(!valid_name("../grab-stg"));
        assert!(!valid_name("grab/stg"));
        assert!(!valid_name(".hidden"));
    }

    #[test]
    fn lists_union_of_aws_and_kube_files() {
        let root = std::env::temp_dir().join(format!("knife-aliases-{}", std::process::id()));
        let aws = root.join("aws");
        let kube = root.join("kube");
        fs::create_dir_all(&aws).unwrap();
        fs::create_dir_all(&kube).unwrap();
        fs::write(aws.join("grab-stg.conf"), "").unwrap();
        fs::write(aws.join("dr.conf"), "").unwrap();
        fs::write(kube.join("grab-stg.yaml"), "apiVersion: v1\n").unwrap();
        fs::write(kube.join("kube-only.yml"), "apiVersion: v1\n").unwrap();

        let aliases = list_from(&aws, &kube);
        let names: Vec<&str> = aliases.iter().map(|alias| alias.name.as_str()).collect();
        assert_eq!(names, vec!["dr", "grab-stg", "kube-only"]);
        assert!(aliases[1].has_aws_config());
        assert!(aliases[1].has_kubeconfig());
        assert!(!aliases[0].has_kubeconfig());

        let _ = fs::remove_dir_all(root);
    }
}
