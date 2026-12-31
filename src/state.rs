use serde_json::{Map, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub type Json = Map<String, Value>;

pub fn home() -> PathBuf {
    env::var("HOME").map(PathBuf::from).unwrap_or_default()
}

/// Open today's state file, creating it when missing. The day comes from the
/// run file while the run is active, the same as the pr-pick state folder.
pub fn open() -> Result<PathBuf, String> {
    let dir = env::var("REIN_PROJECT_CLEANUP_STATE")
        .ok()
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config/rein/project-cleanup"));
    fs::create_dir_all(&dir).map_err(|e| format!("cleanup-next-issue-getter: {}: {e}", dir.display()))?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| format!("cleanup-next-issue-getter: clock: {e}"))?
        .as_secs();
    let mut day = utc_day(now);
    // shortcut: a run with no record for 6 hours counts as over, upgrade when a pass can wait longer than that between records.
    let run = dir.join("run");
    if modified_within(&run, Duration::from_secs(360 * 60)) {
        if let Ok(text) = fs::read_to_string(&run) {
            let d = text.trim_end_matches('\n');
            if !d.is_empty() {
                day = d.to_string();
            }
        }
    }

    let file = dir.join(format!("{day}.json"));
    if !file.exists() {
        fs::write(&file, "{}").map_err(|e| format!("cleanup-next-issue-getter: {}: {e}", file.display()))?;
    }
    Ok(file)
}

fn modified_within(path: &Path, limit: Duration) -> bool {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < limit)
}

/// Read a state file. It must hold one JSON object.
pub fn read(path: &Path) -> Result<Json, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("cleanup-next-issue-getter: {}: {e}", path.display()))?;
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err(format!("cleanup-next-issue-getter: {} is not a JSON object", path.display())),
    }
}

/// The UTC calendar day of a Unix time, as `YYYY-MM-DD`.
pub fn utc_day(unix_secs: u64) -> String {
    // Howard Hinnant's civil-from-days algorithm.
    let z = (unix_secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::utc_day;

    #[test]
    fn formats_utc_days() {
        assert_eq!(utc_day(0), "1970-01-01");
        assert_eq!(utc_day(1_767_139_200), "2025-12-31");
    }
}
