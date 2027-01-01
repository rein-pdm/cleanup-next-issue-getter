use crate::error::{Error, GH_NO_MESSAGE, json_category};
use serde::Deserialize;
use std::{io::Write, process::Command};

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
/// Its stderr is printed in one write under the target, so parallel calls do not mix.
pub fn gh(args: &[&str], target: &str) -> Result<Vec<u8>, Error> {
    let out = Command::new("gh")
        .args(args)
        .output()
        .map_err(|e| Error::GhSpawn {
            target: target.to_string(),
            cause: e,
        })?;
    let mut messages = out.stderr;
    if !out.status.success() && messages.trim_ascii().is_empty() {
        messages = GH_NO_MESSAGE.as_bytes().to_vec();
    }
    if !messages.is_empty() {
        let mut block = format!("gh messages for {target}:\n").into_bytes();
        block.extend_from_slice(&messages);
        if !block.ends_with(b"\n") {
            block.push(b'\n');
        }
        // A closed stderr must not fail the call.
        let _ = std::io::stderr().write_all(&block);
    }
    if !out.status.success() {
        return Err(Error::GhExit {
            target: target.to_string(),
            status: out.status,
        });
    }
    Ok(out.stdout)
}

/// The open issues of one target, in gh's order, without a design under discussion.
/// An issue labelled `wip` or `design`, or whose body starts with the WIP line, is skipped.
pub fn list_open_issues(target: &str) -> Result<Vec<String>, Error> {
    let fields = "url,labels,body";
    let out = if target.contains('/') {
        gh(
            &[
                "issue", "list", "-R", target, "--state", "open", "--limit", "1000", "--json",
                fields,
            ],
            target,
        )?
    } else {
        gh(
            &[
                "search", "issues", "--owner", target, "--state", "open", "--limit", "1000",
                "--json", fields,
            ],
            target,
        )?
    };
    let rows: Vec<IssueRow> = parse_rows(&out, target, "issue list")?;
    Ok(rows
        .into_iter()
        .filter(|r| {
            let wip_label = r
                .labels
                .iter()
                .any(|l| l.name == "wip" || l.name == "design");
            let wip_body = r.body.as_deref().unwrap_or("").starts_with(WIP_PREFIX);
            !wip_label && !wip_body
        })
        .map(|r| r.url)
        .filter(|u| is_issue_url(u))
        .collect())
}

/// True when the URL ends in `/issues/<number>`, so a pull request never passes.
pub fn is_issue_url(url: &str) -> bool {
    let Some((_, number)) = url.rsplit_once("/issues/") else {
        return false;
    };
    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
}

/// Parse the JSON rows `gh` printed. Output that is only whitespace gives no rows.
/// `what` names the rows in the parse error, such as `issue list`.
pub fn parse_rows<T: serde::de::DeserializeOwned>(
    out: &[u8],
    target: &str,
    what: &'static str,
) -> Result<Vec<T>, Error> {
    if out.iter().all(u8::is_ascii_whitespace) {
        return Ok(Vec::new());
    }
    serde_json::from_slice(out).map_err(|e| Error::GhParse {
        target: target.to_string(),
        what,
        kind: json_category(e.classify()),
        line: e.line(),
        column: e.column(),
    })
}

#[cfg(test)]
mod tests {
    use super::parse_rows;
    use crate::error::Error;
    use serde_json::Value;

    #[test]
    fn parse_rows_reads_many_rows_and_whitespace_and_rejects_bad_json() {
        let rows = vec!["{}"; 100].join(",");
        let parsed: Vec<Value> =
            parse_rows(format!("[{rows}]").as_bytes(), "t", "row list").unwrap();
        assert_eq!(parsed.len(), 100);

        let empty: Vec<Value> = parse_rows(b" \n\t ", "t", "row list").unwrap();
        assert!(empty.is_empty());

        assert!(matches!(
            parse_rows::<Value>(b"[", "t", "row list"),
            Err(Error::GhParse {
                what: "row list",
                kind: "JSON ends too early",
                line: 1,
                column: 1,
                ..
            })
        ));
    }

    #[test]
    fn parse_error_names_the_category_but_not_the_input() {
        // serde quotes the value in its own message, so the value must stay out of ours.
        let err = parse_rows::<u32>(b"[\"SECRET\"]", "t", "row list").unwrap_err();
        let text = err.to_string();
        assert!(
            text.contains(
                "JSON has a missing field or a value of the wrong type at line 1 column "
            ),
            "{text}"
        );
        assert!(!text.contains("SECRET"), "{text}");

        let text = parse_rows::<Value>(b"not json", "t", "row list")
            .unwrap_err()
            .to_string();
        assert!(
            text.contains("invalid JSON syntax at line 1 column 2"),
            "{text}"
        );
    }
}
