use comfy_table::{Cell, ContentArrangement, ContentLineStyle, LineStyle, Table, TableStyle};
use serde::Serialize;
use std::path::Path;

use crate::{
    aliases::{self, Alias},
    commands::alias::arg::{AliasCommand, AliasSubCommand, Ls},
    error::Result,
};

pub fn run(cmd: AliasCommand) -> Result<()> {
    match cmd.command {
        AliasSubCommand::Ls(Ls { json }) => {
            let views: Vec<AliasView> = aliases::list().iter().map(AliasView::from_alias).collect();
            if json {
                println!("{}", serde_json::to_string_pretty(&views)?);
            } else {
                println!("{}", render(&views));
            }
            Ok(())
        }
    }
}

#[derive(Debug, Serialize)]
struct AliasView {
    name: String,
    aws_config: Option<String>,
    kubeconfig: Option<String>,
}

impl AliasView {
    fn from_alias(alias: &Alias) -> Self {
        Self {
            name: alias.name.clone(),
            aws_config: alias
                .aws_config
                .as_ref()
                .map(|path| path.display().to_string()),
            kubeconfig: alias
                .kubeconfig
                .as_ref()
                .map(|path| path.display().to_string()),
        }
    }
}

fn render(views: &[AliasView]) -> String {
    if views.is_empty() {
        return format!(
            "No aliases found under {} or {}",
            crate::paths::aws_alias_dir().display(),
            crate::paths::kube_alias_dir().display()
        );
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
    table.set_header(vec![
        Cell::new("ALIAS"),
        Cell::new("AWS CONFIG"),
        Cell::new("KUBECONFIG"),
    ]);

    for view in views {
        table.add_row(vec![
            Cell::new(&view.name),
            Cell::new(path_or_dash(&view.aws_config)),
            Cell::new(path_or_dash(&view.kubeconfig)),
        ]);
    }

    format!("{table}\n\nStart a pinned shell with `knife login --alias <alias>`.")
}

fn path_or_dash(value: &Option<String>) -> String {
    value
        .as_deref()
        .map(shorten)
        .unwrap_or_else(|| "-".to_string())
}

fn shorten(path: &str) -> String {
    crate::paths::shorten(Path::new(path))
}
