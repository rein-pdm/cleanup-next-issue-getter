use serde_json::Value;

/// The issue to clean up next, and whether it is a retry of a stuck pass.
#[derive(Debug, PartialEq)]
pub struct Pick {
    pub issue: String,
    pub retry: bool,
}

/// Pick the first new issue, else the first stuck one. A stuck issue has the
/// state "started". Any other recorded outcome skips the issue for the day.
pub fn next(urls: &[String], seen: &serde_json::Map<String, Value>) -> Option<Pick> {
    let mut best: Option<(u8, &String)> = None;
    for url in urls {
        let rank = match seen.get(url) {
            None => 0,
            Some(Value::String(s)) if s == "started" => 1,
            Some(_) => continue,
        };
        if best.is_none_or(|(r, _)| rank < r) {
            best = Some((rank, url));
        }
    }
    best.map(|(rank, url)| Pick {
        issue: url.clone(),
        retry: rank == 1,
    })
}

#[cfg(test)]
mod tests {
    use super::{Pick, next};
    use serde_json::{Map, Value, json};

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn new_issue_comes_before_stuck() {
        let urls = vec!["a/issues/1".to_string(), "a/issues/2".to_string()];
        let seen = map(json!({"a/issues/1": "started"}));
        assert_eq!(
            next(&urls, &seen),
            Some(Pick {
                issue: "a/issues/2".into(),
                retry: false
            })
        );
    }

    #[test]
    fn stuck_issue_is_picked_as_retry() {
        let urls = vec!["a/issues/1".to_string()];
        let seen = map(json!({"a/issues/1": "started"}));
        assert_eq!(
            next(&urls, &seen),
            Some(Pick {
                issue: "a/issues/1".into(),
                retry: true
            })
        );
    }

    #[test]
    fn retry_outcome_is_never_picked() {
        let urls = vec!["a/issues/1".to_string()];
        let seen = map(json!({"a/issues/1": "retry"}));
        assert_eq!(next(&urls, &seen), None);
    }
}
