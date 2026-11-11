use comfy_table::{Cell, ContentArrangement, ContentLineStyle, LineStyle, Table, TableStyle};
use dialoguer::FuzzySelect;
use serde_json::json;
use std::io::IsTerminal;
use std::path::Path;

use crate::error::KnifeError;
use crate::kubeconfig;
use crate::{
    commands::{
        kube::arg::{Current, KubeCommand, KubeListFormat, KubeSubCommand, Ls, Ns, Use},
        utils::setup_ctrlc,
    },
    error::Result,
};

pub fn run(cmd: KubeCommand) -> Result<()> {
    let KubeCommand {
        kubeconfig,
        command,
        context,
    } = cmd;

    let path = kubeconfig.unwrap_or_else(kubeconfig::active_path);
    let command = match (command, context) {
        (Some(command), None) => command,
        (None, Some(context)) => KubeSubCommand::Use(Use {
            context: Some(context),
        }),
        (None, None) => KubeSubCommand::Ls(Ls {
            format: KubeListFormat::Short,
            json: false,
            all: false,
        }),
        (Some(_), Some(_)) => {
            return Err("a context cannot be combined with a kube subcommand".into());
        }
    };

    match command {
        KubeSubCommand::Ls(Ls { format, json, all }) => {
            let info = kubeconfig::inspect(&path)?;
            let account = if all {
                None
            } else {
                crate::aws_profiles::current_account_id()
            };
            let contexts = kubeconfig::contexts_for_account(&info.contexts, account.as_deref());
            if json || format == KubeListFormat::Json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "kubeconfig": path.display().to_string(),
                        "account": account,
                        "current_context": info.current_context,
                        "namespace": info.namespace,
                        "contexts": contexts,
                    }))?
                );
            } else {
                println!(
                    "{}",
                    render_contexts(
                        &path,
                        &info,
                        &contexts,
                        account.as_deref(),
                        format == KubeListFormat::Wide,
                    )
                );
            }
        }
        KubeSubCommand::Current(Current { json }) => {
            let info = kubeconfig::inspect(&path)?;
            let namespace = info
                .namespace
                .clone()
                .unwrap_or_else(|| "default".to_string());
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "kubeconfig": path.display().to_string(),
                        "context": info.current_context,
                        "namespace": namespace,
                    }))?
                );
            } else {
                println!(
                    "context:    {}\nnamespace:  {}\nkubeconfig: {}",
                    info.current_context.as_deref().unwrap_or("-"),
                    namespace,
                    path.display()
                );
            }
        }
        KubeSubCommand::Use(Use { context }) => {
            let info = kubeconfig::inspect(&path)?;
            if info.contexts.is_empty() {
                return Err(format!("no contexts found in {}", path.display()).into());
            }

            let requested = match context {
                Some(context) => context,
                None => select_context(&info, &path)?,
            };
            let context = info.resolve_context(&requested).ok_or_else(|| {
                format!(
                    "context '{}' not found in {} (available: {})",
                    requested,
                    path.display(),
                    info.contexts.join(", ")
                )
            })?;

            refresh_if_current_account(&path, context);
            kubeconfig::set_current_context(&path, context)?;
            let updated = kubeconfig::inspect(&path)?;
            eprintln!(
                "switched {} to context '{}' (namespace: {})",
                path.display(),
                kubeconfig::short_context(context),
                updated.namespace.as_deref().unwrap_or("default")
            );
        }
        KubeSubCommand::Ns(Ns { namespace }) => {
            kubeconfig::set_namespace(&path, &namespace)?;
            let updated = kubeconfig::inspect(&path)?;
            eprintln!(
                "set namespace '{}' on context '{}' in {}",
                namespace,
                updated.current_context.as_deref().unwrap_or("-"),
                path.display()
            );
        }
    }
    Ok(())
}

fn select_context(info: &kubeconfig::KubeConfig, path: &std::path::Path) -> Result<String> {
    if !std::io::stdin().is_terminal() {
        return Err("no context given and stdin is not a TTY; pass a context name".into());
    }

    let account = crate::aws_profiles::current_account_id();
    let contexts = kubeconfig::contexts_for_account(&info.contexts, account.as_deref());
    if contexts.is_empty() {
        return Err(match account {
            Some(account) => format!(
                "no contexts found for AWS account {account} in {}; use `knife kube ls --all` to see all accounts",
                path.display()
            ),
            None => format!("no contexts found in {}", path.display()),
        }
        .into());
    }

    let labels: Vec<&str> = contexts
        .iter()
        .map(|context| kubeconfig::short_context(context))
        .collect();
    let default = info
        .current_context
        .as_ref()
        .and_then(|current| {
            contexts
                .iter()
                .position(|context| context.as_str() == current)
        })
        .unwrap_or(0);

    setup_ctrlc();
    match FuzzySelect::new()
        .with_prompt("Select kube context")
        .items(&labels)
        .default(default)
        .interact_opt()
    {
        Ok(Some(index)) => Ok(contexts[index].clone()),
        Ok(None) | Err(_) => {
            eprintln!("\nSelection cancelled");
            Err(KnifeError::Cancelled)
        }
    }
}

fn render_contexts(
    path: &std::path::Path,
    info: &kubeconfig::KubeConfig,
    contexts: &[&String],
    account: Option<&str>,
    wide: bool,
) -> String {
    if contexts.is_empty() {
        return format!("No contexts found in {}", path.display());
    }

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
    table.set_header(vec![Cell::new(""), Cell::new("CONTEXT")]);

    for context in contexts {
        let marker = if info.current_context.as_deref() == Some(context.as_str()) {
            "*"
        } else {
            ""
        };
        let label = if wide {
            context.as_str()
        } else {
            kubeconfig::short_context(context)
        };
        table.add_row(vec![Cell::new(marker), Cell::new(label)]);
    }

    let account = account
        .map(|account| format!("account:    {account}\n"))
        .unwrap_or_default();
    format!(
        "{table}\n\nkubeconfig: {}\n{account}namespace:  {}",
        path.display(),
        info.namespace.as_deref().unwrap_or("default")
    )
}

/// Best effort: a failed refresh must never block the switch.
fn refresh_if_current_account(path: &Path, context: &str) {
    let Some(cluster) = kubeconfig::parse_eks_context(context) else {
        return; // not an EKS context, nothing to refresh
    };
    if let Some(active) = crate::aws_profiles::current_account_id()
        && active != cluster.account
    {
        tracing::debug!(
            "skipping refresh: context is in account {}",
            cluster.account
        );
        return;
    }
    eprintln!("refreshing {} ...", cluster.name);
    if let Err(err) = kubeconfig::refresh_eks_entry(path, context) {
        eprintln!("warning: could not refresh the cluster entry: {err}");
    }
}
