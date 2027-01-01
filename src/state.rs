use crate::error::{Error, json_category};
use serde_json::{Map, Value};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub type Json = Map<String, Value>;

pub fn home() -> Result<PathBuf, Error> {
    env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .ok_or(Error::NoHome)
}

/// Open today's state file, creating it when missing. The day comes from the
/// run file while the run is active, the same as the pr-pick state folder.
pub fn open() -> Result<PathBuf, Error> {
    let dir = match env::var_os("REIN_PROJECT_CLEANUP_STATE").filter(|v| !v.is_empty()) {
        Some(v) => PathBuf::from(v),
        None => home()?.join(".config/rein/project-cleanup"),
    };
    fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|source| Error::Clock { cause: source })?
        .as_secs();
    let mut day = utc_day(now);
    // shortcut: a run with no record for 6 hours counts as over, upgrade when a pass can wait longer than that between records.
    let run = dir.join("run");
    if let Some(d) = run_day(&run, Duration::from_secs(360 * 60))? {
        day = d;
    }

    let file = dir.join(format!("{day}.json"));
    if !file.try_exists().map_err(|e| Error::io(&file, e))? {
        fs::write(&file, "{}").map_err(|e| Error::io(&file, e))?;
    }
    Ok(file)
}

/// Reject an existing path that is not a regular file. A FIFO would block the read forever.
/// A metadata error is left to the read, which reports it.
fn check_regular_file(path: &Path) -> Result<(), Error> {
    match fs::metadata(path) {
        Ok(m) if !m.is_file() => Err(Error::NotFile {
            path: path.display().to_string(),
        }),
        _ => Ok(()),
    }
}

/// The day in the run file, or `None` when no run is active. Only a missing
/// run file means no run. Other errors are returned.
fn run_day(path: &Path, limit: Duration) -> Result<Option<String>, Error> {
    check_regular_file(path)?;
    // Read before the age check, so a file that cannot be read is an error at any age.
    let read =
        fs::read_to_string(path).and_then(|text| Ok((text, fs::metadata(path)?.modified()?)));
    let (text, modified) = match read {
        Ok(read) => read,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            return Err(Error::NotText {
                path: path.display().to_string(),
            });
        }
        Err(e) => return Err(Error::io(path, e)),
    };
    let age = modified.elapsed().map_err(|_| Error::FutureMtime {
        path: path.display().to_string(),
    })?;
    if age >= limit {
        return Ok(None);
    }
    let d = text.trim_end_matches('\n');
    if d.is_empty() {
        return Ok(None);
    }
    if !is_day(d) {
        return Err(Error::RunDay {
            path: path.display().to_string(),
        });
    }
    Ok(Some(d.to_string()))
}

/// True for `YYYY-MM-DD` with a month 01-12 and a day 01-31. The day is not checked against the month.
fn is_day(d: &str) -> bool {
    // Digits are checked first, so the byte slices below are ASCII and cannot panic.
    let shape = d.len() == 10
        && d.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        });
    shape && ("01"..="12").contains(&&d[5..7]) && ("01"..="31").contains(&&d[8..10])
}

/// Read a state file. It must hold one JSON object.
/// `what` names the record in the error, such as `record of cleaned issues`.
pub fn read(path: &Path, what: &'static str) -> Result<Json, Error> {
    check_regular_file(path)?;
    let not_object = |detail: String| Error::NotObject {
        path: path.display().to_string(),
        what,
        detail,
    };
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            return Err(not_object("not UTF-8 text".to_string()));
        }
        Err(e) => return Err(Error::io(path, e)),
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(not_object("expected a JSON object".to_string())),
        Err(e) => Err(not_object(format!(
            "{} at line {} column {}",
            json_category(e.classify()),
            e.line(),
            e.column()
        ))),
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
