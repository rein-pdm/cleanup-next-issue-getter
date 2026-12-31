//! Print the next open GitHub issue to clean up for rein project cleanup.

mod pick;
mod target;

use cleanup_next_issue_getter::{error, github, state};
use serde::Serialize;
use std::{env, process::ExitCode};

#[derive(Serialize)]
struct Output {
    issue: String,
    retry: bool,
    none: bool,
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(out) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&out).expect("output serializes")
            );
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("cleanup-next-issue-getter: {msg}");
            ExitCode::from(if matches!(msg, error::Error::Usage) {
                2
            } else {
                1
            })
        }
    }
}

fn run(args: &[String]) -> Result<Output, error::Error> {
    if args.is_empty() {
        return Err(error::Error::Usage);
    }
    let targets = args
        .iter()
        .map(|a| target::normalize(a))
        .collect::<Result<Vec<_>, _>>()?;
    let state_file = state::open()?;
    let seen = state::read(&state_file, "record of cleaned issues")?;

    let mut urls = Vec::new();
    for t in &targets {
        urls.extend(github::list_open_issues(t)?);
    }

    Ok(match pick::next(&urls, &seen) {
        Some(p) => Output {
            issue: p.issue,
            retry: p.retry,
            none: false,
        },
        None => Output {
            issue: "-".into(),
            retry: false,
            none: true,
        },
    })
}
