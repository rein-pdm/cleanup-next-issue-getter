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
    match args()
        .and_then(|args| run(&args))
        .and_then(|out| print(&out))
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            report(&msg);
            ExitCode::from(if matches!(msg, error::Error::Usage) {
                2
            } else {
                1
            })
        }
    }
}

/// One stderr line for a failure or a warning. A closed stderr must not fail the run.
fn report(e: &error::Error) {
    let _ = writeln!(std::io::stderr(), "cleanup-next-issue-getter: {e}");
}

/// The arguments after the program name. An argument that is not UTF-8 is a bad target.
fn args() -> Result<Vec<String>, error::Error> {
    env::args_os()
        .skip(1)
        .map(|a| {
            a.into_string().map_err(|a| error::Error::BadTarget {
                target: a.to_string_lossy().into_owned(),
            })
        })
        .collect()
}

/// `println!` panics when stdout cannot be written, so the write and flush report an error instead.
fn print(out: &Output) -> Result<(), error::Error> {
    let text = serde_json::to_string_pretty(out).expect("output serializes");
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{text}")
        .and_then(|()| stdout.flush())
        .map_err(|cause| error::Error::Output { cause })
}

fn run(args: &[String]) -> Result<Output, error::Error> {
    if args.is_empty() {
        return Err(error::Error::Usage);
    }
    let targets = all(args.iter().map(|a| target::normalize(a)))?;
    let state_file = state::open()?;
    let seen = state::read(&state_file, "record of cleaned issues")?;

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
                    report(&error::Error::ThreadSpawn {
                        target: t.clone(),
                        cause: e,
                    });
                    github::list_open_issues(t)
                }
            }));
        });
    }
    let urls = all(lists)?.concat();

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

/// Every failure gets its line, in input order. `main` prints the returned one.
fn all<T>(
    results: impl IntoIterator<Item = Result<T, error::Error>>,
) -> Result<Vec<T>, error::Error> {
    let mut values = Vec::new();
    let mut errors = Vec::new();
    for result in results {
        match result {
            Ok(v) => values.push(v),
            Err(e) => errors.push(e),
        }
    }
    if let Some(last) = errors.pop() {
        for e in errors {
            report(&e);
        }
        return Err(last);
    }
    Ok(values)
}
