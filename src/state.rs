use crate::error::Error;
use serde_json::{Map, Value};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub type Json = Map<String, Value>;

pub fn home() -> Result<PathBuf, Error> {
    env::var("HOME").ok().filter(|v| !v.is_empty()).map(PathBuf::from).ok_or(Error::NoHome)
}

/// Open today's state file, creating it when missing. The day comes from the
/// run file while the run is active, the same as the pr-pick state folder.
pub fn open() -> Result<PathBuf, Error> {
    let dir = match env::var("REIN_PROJECT_CLEANUP_STATE").ok().filter(|v| !v.is_empty()) {
        Some(v) => PathBuf::from(v),
        None => home()?.join(".config/rein/project-cleanup"),
    };
    fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| Error::Clock { detail: e.to_string() })?
        .as_secs();
    let mut day = utc_day(now);
    // shortcut: a run with no record for 6 hours counts as over, upgrade when a pass can wait longer than that between records.
    let run = dir.join("run");
    // A missing run file means no run is active; any other error is a failure.
    let run_meta = match fs::metadata(&run) {
        Ok(m) => Some(m),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(Error::io(&run, e)),
    };
    if run_meta.is_some_and(|m| modified_within(&m, Duration::from_secs(360 * 60))) {
        let text = fs::read_to_string(&run).map_err(|e| Error::io(&run, e))?;
        let d = text.trim_end_matches('\n');
        if !d.is_empty() {
            day = d.to_string();
        }
    }

    let file = dir.join(format!("{day}.json"));
    if !file.exists() {
        fs::write(&file, "{}").map_err(|e| Error::io(&file, e))?;
    }
    Ok(file)
}

/// A modification time in the future is not recent, so the run is ignored.
fn modified_within(meta: &fs::Metadata, limit: Duration) -> bool {
    meta.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age < limit)
}

/// Read a state file. It must hold one JSON object.
pub fn read(path: &Path) -> Result<Json, Error> {
    let text = fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
    let not_object = |detail: String| Error::NotObject { path: path.display().to_string(), detail };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(not_object("expected a JSON object".to_string())),
        Err(e) => Err(not_object(format!("line {} column {}", e.line(), e.column()))),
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
