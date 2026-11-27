use std::{
    io::{self, Write},
    process::{Command, Stdio},
};

use crate::{
    commands::utils,
    error::{KnifeError, Result},
};

pub fn pick<T: AsRef<str>>(prompt: &str, items: &[T], default: usize) -> Result<Option<usize>> {
    if items.is_empty() {
        return Ok(None);
    }
    let labels: Vec<&str> = items.iter().map(AsRef::as_ref).collect();

    if utils::is_cmd_installed("fzf") {
        pick_with_fzf(prompt, &labels)
    } else {
        pick_with_dialoguer(prompt, &labels, default)
    }
}

fn pick_with_fzf(prompt: &str, items: &[&str]) -> Result<Option<usize>> {
    let mut child = Command::new("fzf")
        .arg("--delimiter=\t")
        .arg("--with-nth=2..")
        .arg("--no-multi")
        .arg(format!("--prompt={prompt}> "))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| KnifeError::External {
            program: "fzf",
            detail: e.to_string(),
        })?;

    let input = render_fzf_items(items);
    let mut stdin = child.stdin.take().ok_or_else(|| KnifeError::External {
        program: "fzf",
        detail: "stdin was not piped".into(),
    })?;

    let writer = std::thread::spawn(move || -> io::Result<()> {
        stdin.write_all(input.as_bytes())?;
        stdin.flush()
    });

    let output = child.wait_with_output().map_err(|e| KnifeError::External {
        program: "fzf",
        detail: e.to_string(),
    })?;

    // a written error here means fzf closes the pipe early, we could depend
    // on the status to check that.
    let _ = writer.join();

    let stdout = String::from_utf8_lossy(&output.stdout);

    match output.status.code() {
        // 0 with no line means cancel
        Some(0) if !stdout.trim().is_empty() => Ok(parse_select(&stdout)),
        // 1 = no match, 130 = ^C/Esc
        Some(1) | Some(0) | Some(130) => Ok(None),
        Some(code) => Err(KnifeError::External {
            program: "fzf",
            detail: format!("exited with status {code}"),
        }),
        None => Err(KnifeError::External {
            program: "fzf",
            detail: "unexpectedly terminated".into(),
        }),
    }
}
/// render items in to (<idx>\t<label>\n)*
fn render_fzf_items(items: &[&str]) -> String {
    let mut input = String::new();
    for (i, label) in items.iter().enumerate() {
        input.push_str(&i.to_string());
        input.push('\t');
        let label = label.replace(['\n', '\t'], " ");
        input.push_str(&label);
        input.push('\n');
    }
    input
}

/// parse idx\tlabel and get the chosen index out. First line wins
fn parse_select(stdout: &str) -> Option<usize> {
    let line = stdout.lines().next()?;
    let field = line.split_once('\t').map_or(line, |(index, _)| index);
    field.trim().parse().ok()
}

fn pick_with_dialoguer(prompt: &str, items: &[&str], default: usize) -> Result<Option<usize>> {
    let prompt = prompt.to_owned();
    let selection = dialoguer::FuzzySelect::new()
        .with_prompt(prompt)
        .items(items)
        .default(default.min(items.len().saturating_sub(1)))
        .interact_opt()
        .map_err(|e| KnifeError::External {
            program: "dialoguer",
            detail: e.to_string(),
        })?;
    Ok(selection)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_select_reads_the_index_field() {
        assert_eq!(parse_select("12\tsess-a\n13\tsess-b"), Some(12));
        assert_eq!(parse_select("0\tonly\n"), Some(0));
        assert_eq!(parse_select(" 7 \n"), Some(7)); // --accept-nth shape
        assert_eq!(parse_select(""), None);
        assert_eq!(parse_select("not-a-number\tlabel"), None);
    }

    #[test]
    fn render_fzf_items_keeps_one_line_per_item() {
        let items = vec!["a\nb", "c\td"];
        assert_eq!(render_fzf_items(&items), "0\ta b\n1\tc d\n");
    }
}
