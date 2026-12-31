use crate::error::Error;
use serde::Deserialize;
use std::process::{Command, Stdio};

/// One open issue as `gh` lists it.
#[derive(Deserialize)]
struct IssueRow {
    url: String,
    #[serde(default)]
    labels: Vec<Label>,
    #[serde(default)]
    body: Option<String>,
}

#[derive(Deserialize)]
struct Label {
    name: String,
}

/// The line that marks an issue as work in progress, from the issue-creation process.
const WIP_PREFIX: &str = "🚧 Work in progress";

/// Run `gh` and return its stdout, or an error when it fails.
fn gh(args: &[&str], target: &str) -> Result<Vec<u8>, Error> {
    let out = Command::new("gh")
        .args(args)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| Error::Gh { target: target.to_string(), detail: e.to_string() })?;
    if !out.status.success() {
        return Err(Error::Gh { target: target.to_string(), detail: out.status.to_string() });
    }
    Ok(out.stdout)
}

/// The open issues of one target, in gh's order, without a design under discussion.
/// An issue labelled `wip` or `design`, or whose body starts with the WIP line, is skipped.
pub fn list_open_issues(target: &str) -> Result<Vec<String>, Error> {
    let fields = "url,labels,body";
    let out = if target.contains('/') {
        gh(&["issue", "list", "-R", target, "--state", "open", "--limit", "1000", "--json", fields], target)?
    } else {
        gh(&["search", "issues", "--owner", target, "--state", "open", "--limit", "1000", "--json", fields], target)?
    };
    let rows: Vec<IssueRow> = if out.iter().all(u8::is_ascii_whitespace) {
        Vec::new()
    } else {
        serde_json::from_slice(&out)
            .map_err(|e| Error::GhParse { target: target.to_string(), detail: format!("line {} column {}", e.line(), e.column()) })?
    };
    Ok(rows
        .into_iter()
        .filter(|r| {
            let wip_label = r.labels.iter().any(|l| l.name == "wip" || l.name == "design");
            let wip_body = r.body.as_deref().unwrap_or("").starts_with(WIP_PREFIX);
            !wip_label && !wip_body
        })
        .map(|r| r.url)
        .filter(|u| is_issue_url(u))
        .collect())
}

/// True when the URL ends in `/issues/<number>`, so a pull request never passes.
pub fn is_issue_url(url: &str) -> bool {
    let Some((_, number)) = url.rsplit_once("/issues/") else { return false };
    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
}
