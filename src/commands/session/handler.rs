use chrono::{Local, TimeZone};
use comfy_table::{Cell, ContentArrangement, ContentLineStyle, LineStyle, Table, TableStyle};
use dialoguer::FuzzySelect;
use std::{collections::HashSet, io::IsTerminal};

use crate::{
    commands::{
        session::arg::{Ls, SessionCommand, SessionSubCommand, Switch},
        utils::setup_ctrlc,
    },
    error::{KnifeError, Result},
};
use crate::{
    hc,
    sessions::{self, Session},
};

/// this is the session that has an hc terminal to attach to.
#[derive(Clone, Copy)]
struct HcSession<'a> {
    session: &'a Session,
    hc_address: &'a str,
}

pub fn run(cmd: SessionCommand) -> Result<()> {
    let sessions = collect_sessions();
    match cmd.command {
        SessionSubCommand::Ls(Ls { json }) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&sessions)?);
            } else {
                println!("{}", render(&sessions));
            }
        }
        SessionSubCommand::Switch(Switch { target }) => {
            if !hc::available() {
                return Err("`knife session switch` requires herdr-core's `hc` on PATH".into());
            }
            if !std::io::stdin().is_terminal() {
                return Err("`knife session switch` requires a TTY".into());
            }
            setup_ctrlc();

            let candidates: Vec<HcSession> = sessions
                .iter()
                .filter_map(|session| {
                    session.hc_terminal.as_deref().map(|address| HcSession {
                        session,
                        hc_address: address,
                    })
                })
                .collect();
            if candidates.is_empty() {
                return Err(
                    "No hc-backed knife sessions. Start one with `knife login --hc <alias>`."
                        .into(),
                );
            }

            let address = match target {
                Some(target) => resolve_target(&candidates, &target)?,
                None if candidates.len() == 1 => candidates[0].hc_address.to_string(),
                None => pick(&candidates)?,
            };
            let err = hc::attach(&address);
            return Err(format!("failed to attach to hc terminal '{address}': {err}").into());
        }
    }
    Ok(())
}

/// Local session records plus hc terminals that carry knife labels but whose
/// record was lost (or pruned). The local record supplies the display data; hc
/// is the source of truth for whether an hc-backed terminal is still alive.
fn collect_sessions() -> Vec<Session> {
    let mut sessions = sessions::list();
    let mut seen: HashSet<String> = sessions
        .iter()
        .filter_map(|session| session.hc_terminal.clone())
        .collect();

    if hc::available()
        && hc::server_running()
        && let Ok(terminals) = hc::list_knife()
    {
        for terminal in terminals {
            if seen.insert(terminal.address.clone()) {
                sessions.push(sessions::from_hc(&terminal));
            }
        }
    }

    sessions.sort_by_key(|session| session.started_at);
    sessions
}

fn resolve_target(candidates: &[HcSession], target: &str) -> Result<String> {
    let matches: Vec<HcSession> = candidates
        .iter()
        .copied()
        .filter(|c| {
            c.session.id == target
                || c.hc_address == target
                || c.session.alias.as_deref() == Some(target)
                || c.session.profile == target
        })
        .collect();

    match matches.len() {
        1 => Ok(matches[0].hc_address.to_string()),
        0 => {
            // Allow a direct hc address or name, but never attach to a
            // terminal that knife did not start.
            if let Ok(terminal) = hc::get(target)
                && terminal.label("knife.managed") == Some("1")
            {
                return Ok(terminal.address);
            }
            Err(format!("no hc-backed session matches '{target}'").into())
        }
        _ => pick(&matches),
    }
}

fn pick(candidates: &[HcSession]) -> Result<String> {
    if !std::io::stdin().is_terminal() {
        return Err("interactive session selection requires a TTY; pass a session id".into());
    }

    let current = sessions::current_id();
    let labels: Vec<String> = candidates
        .iter()
        .map(|c| {
            let session = c.session;
            let marker = if current.as_deref() == Some(session.id.as_str()) {
                "*"
            } else {
                " "
            };
            format!(
                "{marker} {}  {} / {}  hc:{}",
                session.id,
                display(session.alias.as_deref()),
                session.profile,
                c.hc_address,
            )
        })
        .collect();
    let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();

    match FuzzySelect::new()
        .with_prompt("Switch to session")
        .items(&label_refs)
        .default(0)
        .interact_opt()
    {
        Ok(Some(index)) => Ok(candidates[index].hc_address.to_string()),
        Ok(None) | Err(_) => {
            eprintln!("\nSelection cancelled");
            Err(KnifeError::Cancelled)
        }
    }
}

fn render(sessions: &[Session]) -> String {
    if sessions.is_empty() {
        return "No live knife sessions. Start one with `knife login`.".to_string();
    }

    let current = sessions::current_id();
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
        Cell::new(""),
        Cell::new("PID"),
        Cell::new("ALIAS"),
        Cell::new("PROFILE"),
        Cell::new("REGION"),
        Cell::new("CONTEXT"),
        Cell::new("HC"),
        Cell::new("TTY"),
        Cell::new("TMUX"),
        Cell::new("STARTED"),
        Cell::new("CWD"),
    ]);

    for session in sessions {
        let marker = if current.as_deref() == Some(session.id.as_str()) {
            "*"
        } else {
            ""
        };
        table.add_row(vec![
            Cell::new(marker),
            Cell::new(session.pid),
            Cell::new(display(session.alias.as_deref())),
            Cell::new(&session.profile),
            Cell::new(display(session.region.as_deref())),
            Cell::new(display(session.kube_context.as_deref())),
            Cell::new(display(session.hc_terminal.as_deref())),
            Cell::new(display(session.tty.as_deref())),
            Cell::new(display(session.tmux_pane.as_deref())),
            Cell::new(started_at(session.started_at)),
            Cell::new(display(session.cwd.as_deref())),
        ]);
    }

    format!(
        "{table}\n\n`*` is the session this shell runs in. Sessions with an HC address \
         can be reattached with `knife session switch <id>`; legacy exec sessions cannot."
    )
}

fn display(value: Option<&str>) -> String {
    value.map(str::to_string).unwrap_or_else(|| "-".to_string())
}

fn started_at(secs: u64) -> String {
    Local
        .timestamp_opt(secs as i64, 0)
        .single()
        .map(|time| time.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "-".to_string())
}
