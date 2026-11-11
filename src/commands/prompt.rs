use std::io::IsTerminal;

use crate::{aliases, aws_profiles, error::Result, kubeconfig};
use clap::{Args, ValueEnum};

/// Print the AWS/kube context pinned in this shell as one line, for a prompt.
#[derive(Debug, Args)]
pub struct PromptCommand {
    /// Line template. Fields: {alias} {profile} {region} {account} {context}
    /// {namespace} {session}. A missing field renders empty.
    #[arg(long, value_name = "TEMPLATE")]
    pub format: Option<String>,
    /// Print one field only (for prompts that colour each part).
    #[arg(long, value_name = "FIELD")]
    pub field: Option<Field>,
    /// Colour the line: auto (TTY only), always, never.
    #[arg(long, value_enum, default_value = "auto")]
    pub color: ColorChoice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "lowercase")]
pub enum Field {
    Alias,
    Profile,
    Context,
    Namespace,
    Session,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "lowercase")]
pub enum ColorChoice {
    Auto,
    Always,
    Never,
}

/// What a prompt needs, read from env and local files. No AWS calls.
#[derive(Debug, Default)]
pub struct Context {
    pub alias: Option<String>,
    pub profile: Option<String>,
    pub account: Option<String>,
    pub context: Option<String>, // full EKS ARN
    pub namespace: Option<String>,
    pub session: Option<String>,
}

impl Context {
    fn read_env() -> Self {
        let env = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        Self {
            alias: aliases::current().map(|alias| alias.name),
            profile: env("AWS_PROFILE").or_else(|| env("AWS_DEFAULT_PROFILE")),
            session: env("KNIFE_SESSION_ID"),
            ..Default::default()
        }
    }

    fn read(&mut self) {
        self.account = aws_profiles::current_account_id();
        if let Ok(info) = kubeconfig::inspect(&kubeconfig::active_path()) {
            self.context = info.current_context;
            self.namespace = info.namespace;
        };
    }

    fn pinned(&self) -> bool {
        self.alias.is_some() || self.profile.is_some()
    }

    fn short_context(&self) -> Option<String> {
        self.context
            .as_deref()
            .map(|context| kubeconfig::short_context(context).to_string())
    }
}

impl PromptCommand {
    pub fn execute(self) -> Result<()> {
        let mut ctx = Context::read_env();
        if !ctx.pinned() {
            return Ok(()); // print nothing; starship hides the module
        }

        ctx.read();
        if let Some(field) = self.field {
            println!("{}", field_value(&ctx, field));
            return Ok(());
        }
        let line = match &self.format {
            Some(template) => render_template(&ctx, template),
            None => render_default(&ctx),
        };
        println!("{}", paint(&line, self.color));
        Ok(())
    }
}

fn field_value(ctx: &Context, field: Field) -> String {
    match field {
        Field::Alias => ctx.alias.clone(),
        Field::Profile => ctx.profile.clone(),
        Field::Context => ctx.short_context(),
        Field::Namespace => ctx.namespace.clone(),
        Field::Session => ctx.session.clone(),
    }
    .unwrap_or_default()
}

fn render_default(ctx: &Context) -> String {
    let mut parts: Vec<String> = Vec::new();

    // aws part: alias/profile@region, any piece may be missing
    let who: Vec<&str> = [ctx.alias.as_deref(), ctx.profile.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    if !who.is_empty() {
        parts.push(who.join("/"));
    }

    // kube part: ⎈ context/namespace
    if let Some(context) = ctx.short_context() {
        let namespace = ctx.namespace.as_deref().unwrap_or("default");
        parts.push(format!("⎈ {context}/{namespace}"));
    }

    parts.join(" ")
}

fn render_template(ctx: &Context, template: &str) -> String {
    let mut out = template.to_string();
    for (key, value) in [
        ("{alias}", ctx.alias.clone()),
        ("{profile}", ctx.profile.clone()),
        ("{account}", ctx.account.clone()),
        ("{context}", ctx.short_context()),
        ("{namespace}", ctx.namespace.clone()),
        ("{session}", ctx.session.clone()),
    ] {
        out = out.replace(key, value.as_deref().unwrap_or(""));
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Colour: alias red on prod, cyan otherwise; kube part dimmed.
fn paint(line: &str, choice: ColorChoice) -> String {
    let enabled = match choice {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => {
            std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none()
        }
    };
    if !enabled {
        return line.to_string();
    }
    let accent = "36";
    // First segment = AWS part, rest = kube part.
    match line.split_once(' ') {
        Some((aws, kube)) => format!("\x1b[{accent}m{aws}\x1b[0m \x1b[2m{kube}\x1b[0m"),
        None => format!("\x1b[{accent}m{line}\x1b[0m"),
    }
}
