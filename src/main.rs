//! Print the next open GitHub issue to clean up for rein project cleanup.

mod pick;
mod target;

use cleanup_next_issue_getter::{error, github, state};
use serde::Serialize;
use std::{env, io::Write, process::ExitCode};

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
    let seen = state::read(
        &state_file,
        "record of cleaned issues",
        "its recorded outcomes are lost",
    )?;

    // Run the gh calls in parallel, a few at a time: many targets would run out of file
    // descriptors and hit the GitHub search rate limit.
    let mut lists = Vec::new();
    for batch in targets.chunks(4) {
        std::thread::scope(|s| {
            let handles: Vec<_> = batch
                .iter()
                .map(|t| {
                    let call = move || github::list_open_issues(t);
                    (t, std::thread::Builder::new().spawn_scoped(s, call))
                })
                .collect();
            lists.extend(handles.into_iter().map(|(t, h)| match h {
                Ok(h) => h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)),
                Err(e) => {
                    // A closed stderr must not fail the run.
                    let _ = writeln!(
                        std::io::stderr(),
                        "cleanup-next-issue-getter: no thread for {t}, running its gh call alone: {e}"
                    );
                    github::list_open_issues(t)
                }
            }));
        });
    }
    let mut urls = Vec::new();
    let mut errors = Vec::new();
    for list in lists {
        match list {
            Ok(found) => urls.extend(found),
            Err(e) => errors.push(e),
        }
    }
    // Every failed target gets its line, in target order. `main` prints the returned one.
    if let Some(last) = errors.pop() {
        for e in errors {
            let _ = writeln!(std::io::stderr(), "cleanup-next-issue-getter: {e}");
        }
        return Err(last);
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
