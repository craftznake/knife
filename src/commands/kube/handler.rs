use comfy_table::{Cell, ContentArrangement, ContentLineStyle, LineStyle, Table, TableStyle};
use serde_json::json;

use crate::commands::{
    CommandHandler, Output,
    kube::arg::{Current, KubeCommand, KubeSubCommand, Ls, Ns, Use},
};
use crate::kubeconfig;

pub struct KubeHandler {
    cmd: KubeCommand,
}

impl KubeHandler {
    pub fn new(cmd: KubeCommand) -> Self {
        Self { cmd }
    }
}

impl CommandHandler for KubeHandler {
    async fn execute(self) -> Result<Output, Box<dyn std::error::Error>> {
        let output = Output::new(false);
        let KubeCommand {
            kubeconfig,
            command,
        } = self.cmd;
        let path = kubeconfig.unwrap_or_else(kubeconfig::active_path);

        match command {
            KubeSubCommand::Ls(Ls { json }) => {
                let info = kubeconfig::inspect(&path)?;
                if json {
                    output.stdout(&serde_json::to_string_pretty(&json!({
                        "kubeconfig": path.display().to_string(),
                        "current_context": info.current_context,
                        "namespace": info.namespace,
                        "contexts": info.contexts,
                    }))?);
                } else {
                    output.stdout(&render_contexts(&path, &info));
                }
            }
            KubeSubCommand::Current(Current { json }) => {
                let info = kubeconfig::inspect(&path)?;
                let namespace = info
                    .namespace
                    .clone()
                    .unwrap_or_else(|| "default".to_string());
                if json {
                    output.stdout(&serde_json::to_string_pretty(&json!({
                        "kubeconfig": path.display().to_string(),
                        "context": info.current_context,
                        "namespace": namespace,
                    }))?);
                } else {
                    output.stdout(&format!(
                        "context:    {}\nnamespace:  {}\nkubeconfig: {}",
                        info.current_context.as_deref().unwrap_or("-"),
                        namespace,
                        path.display()
                    ));
                }
            }
            KubeSubCommand::Use(Use { context }) => {
                let info = kubeconfig::inspect(&path)?;
                if !info.has_context(&context) {
                    return Err(format!(
                        "context '{}' not found in {} (available: {})",
                        context,
                        path.display(),
                        info.contexts.join(", ")
                    )
                    .into());
                }
                kubeconfig::set_current_context(&path, &context)?;
                let updated = kubeconfig::inspect(&path)?;
                output.stderr(&format!(
                    "switched {} to context '{}' (namespace: {})",
                    path.display(),
                    context,
                    updated.namespace.as_deref().unwrap_or("default")
                ));
            }
            KubeSubCommand::Ns(Ns { namespace }) => {
                kubeconfig::set_namespace(&path, &namespace)?;
                let updated = kubeconfig::inspect(&path)?;
                output.stderr(&format!(
                    "set namespace '{}' on context '{}' in {}",
                    namespace,
                    updated.current_context.as_deref().unwrap_or("-"),
                    path.display()
                ));
            }
        }
        Ok(output)
    }
}

fn render_contexts(path: &std::path::Path, info: &kubeconfig::KubeConfig) -> String {
    if info.contexts.is_empty() {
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

    for context in &info.contexts {
        let marker = if info.current_context.as_deref() == Some(context) {
            "*"
        } else {
            ""
        };
        table.add_row(vec![Cell::new(marker), Cell::new(context)]);
    }

    format!(
        "{table}\n\nkubeconfig: {}\nnamespace:  {}",
        path.display(),
        info.namespace.as_deref().unwrap_or("default")
    )
}
