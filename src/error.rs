use serde_json::error::Category;
use std::{fmt, io, path::Path, process::ExitStatus, time::SystemTimeError};

/// Every failure of a run. `code` is stable; `Display` is the one stderr line.
/// `detail` never holds issue data, only error text or a position.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// No target was given.
    Usage,
    /// A target is not an owner, `owner/repo` or GitHub URL.
    BadTarget { target: String },
    /// `HOME` is needed for the state folder, but is unset or empty.
    NoHome,
    /// A file or folder could not be used.
    Io { path: String, cause: io::Error },
    /// The run file or state file exists but is not a regular file, such as a folder or a FIFO.
    NotFile { path: String },
    /// The run file holds bytes that are not UTF-8 text.
    NotText { path: String },
    /// The run file has a modification time after now.
    FutureMtime { path: String },
    /// The run file text is not a `YYYY-MM-DD` day. The text is never printed.
    RunDay { path: String },
    /// The system clock is before 1970.
    Clock { cause: SystemTimeError },
    /// The state file is not one JSON object, which includes not being JSON at all.
    NotObject {
        path: String,
        what: &'static str,
        detail: String,
    },
    /// `gh` could not start.
    GhSpawn { target: String, cause: io::Error },
    /// `gh` started and failed.
    GhExit { target: String, status: ExitStatus },
    /// No thread could start for a target. Its `gh` call runs on the main thread.
    ThreadSpawn { target: String, cause: io::Error },
    /// The `gh` output is not JSON, or not the expected rows. Only the position and the failure category are kept.
    GhParse {
        target: String,
        what: &'static str,
        kind: Category,
        line: usize,
        column: usize,
    },
    /// The result could not be written to stdout.
    Output { cause: io::Error },
}

impl std::error::Error for Error {}

impl Error {
    pub fn io(path: &Path, cause: io::Error) -> Self {
        Error::Io {
            path: path.display().to_string(),
            cause,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Error::Usage => "E_USAGE",
            Error::BadTarget { .. } => "E_BAD_TARGET",
            Error::NoHome => "E_NO_HOME",
            Error::Io { .. } => "E_IO",
            Error::NotFile { .. } => "E_NOT_FILE",
            Error::NotText { .. } => "E_NOT_TEXT",
            Error::FutureMtime { .. } => "E_RUN_FILE_FUTURE",
            Error::RunDay { .. } => "E_RUN_FILE_DAY",
            Error::Clock { .. } => "E_CLOCK",
            Error::NotObject { .. } => "E_STATE_NOT_OBJECT",
            Error::GhSpawn { .. } => "E_GH_SPAWN",
            Error::GhExit { .. } => "E_GH",
            Error::GhParse { .. } => "E_GH_PARSE",
            Error::ThreadSpawn { .. } => "E_THREAD_SPAWN",
            Error::Output { .. } => "E_OUTPUT",
        }
    }
}

/// The gh message when gh fails without printing one. It ends with the code, as the other messages do.
pub(crate) const GH_NO_MESSAGE: &str =
    "gh printed no message, run `gh auth status` and run again (E_GH)";

/// The advice for an I/O failure, by its kind.
fn io_advice(kind: io::ErrorKind) -> &'static str {
    match kind {
        io::ErrorKind::PermissionDenied => "check its permissions",
        io::ErrorKind::StorageFull => "free disk space",
        io::ErrorKind::InvalidData => "fix or delete the file",
        _ => "fix the cause and run again",
    }
}

/// The words for a JSON failure kind, shared by the state and gh parse errors. serde's own message is never printed, because it can quote input.
pub(crate) fn json_category(kind: Category) -> &'static str {
    match kind {
        Category::Io => "JSON read failed",
        Category::Syntax => "invalid JSON syntax",
        Category::Data => "JSON has a value of the wrong type",
        Category::Eof => "JSON ends too early",
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (sentence, detail) = match self {
            Error::Usage => (
                "no target given, pass at least one owner or owner/repo".to_string(),
                None,
            ),
            Error::BadTarget { target } => (
                format!(
                    "target {target:?} is not an owner, owner/repo or GitHub URL, pass one of these forms"
                ),
                None,
            ),
            Error::NoHome => (
                "HOME is not set or is empty, set HOME or REIN_PROJECT_CLEANUP_STATE".to_string(),
                None,
            ),
            Error::Io { path, cause } => (
                format!("could not use {path}, {}", io_advice(cause.kind())),
                Some(cause.to_string()),
            ),
            Error::NotFile { path } => (
                format!("{path} is not a regular file, move it or delete it"),
                None,
            ),
            Error::NotText { path } => (
                format!("{path} is not UTF-8 text, fix it or delete it"),
                None,
            ),
            Error::FutureMtime { path } => (
                format!(
                    "{path} has a modification time in the future, check the system clock and the file time"
                ),
                None,
            ),
            Error::RunDay { path } => (
                format!("{path} does not hold a YYYY-MM-DD day, fix the file or delete it"),
                None,
            ),
            Error::Clock { cause } => (
                "system clock is before 1970, set the system clock".to_string(),
                Some(cause.to_string()),
            ),
            Error::NotObject { path, what, detail } => (
                format!(
                    "{path} is not a valid {what}. Fix the file, or delete it (the data in it is lost)"
                ),
                Some(detail.clone()),
            ),
            Error::GhSpawn { target, cause } => (
                match cause.kind() {
                    io::ErrorKind::NotFound => {
                        format!("could not run gh for {target}, gh must be installed and on PATH")
                    }
                    _ => format!("could not run gh for {target}, fix the cause and run again"),
                },
                Some(cause.to_string()),
            ),
            Error::GhExit { target, status } => (
                format!("gh failed for {target}, see the gh message above"),
                Some(status.to_string()),
            ),
            Error::ThreadSpawn { target, cause } => (
                format!("no thread for {target}, running its gh call alone"),
                Some(cause.to_string()),
            ),
            Error::GhParse {
                target,
                what,
                kind,
                line,
                column,
            } => (
                format!(
                    "gh output for {target} is not the expected {what} JSON, update gh and run again"
                ),
                Some(format!(
                    "{} at line {line} column {column}",
                    json_category(*kind)
                )),
            ),
            Error::Output { cause } => (
                "could not write the result to stdout, check where stdout goes and free disk space"
                    .to_string(),
                Some(cause.to_string()),
            ),
        };
        write!(f, "{sentence} ({})", self.code())?;
        match detail {
            Some(d) => write!(f, ": {d}"),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Error, json_category};
    use serde_json::error::Category;
    use std::{
        io,
        time::{Duration, UNIX_EPOCH},
    };

    #[cfg(unix)]
    #[test]
    fn codes_and_lines_are_stable() {
        let clock = || {
            UNIX_EPOCH
                .duration_since(UNIX_EPOCH + Duration::from_secs(5))
                .unwrap_err()
        };
        // A raw wait status holds the exit code in its second byte.
        let exit = || std::os::unix::process::ExitStatusExt::from_raw(3 << 8);
        let cases = [
            (Error::Usage, "E_USAGE", "no target given, pass at least one owner or owner/repo (E_USAGE)".to_string()),
            (Error::BadTarget { target: "x".into() }, "E_BAD_TARGET", "target \"x\" is not an owner, owner/repo or GitHub URL, pass one of these forms (E_BAD_TARGET)".to_string()),
            (Error::NoHome, "E_NO_HOME", "HOME is not set or is empty, set HOME or REIN_PROJECT_CLEANUP_STATE (E_NO_HOME)".to_string()),
            (
                Error::Io { path: "/p".into(), cause: io::Error::other("denied") },
                "E_IO",
                "could not use /p, fix the cause and run again (E_IO): denied".to_string(),
            ),
            (
                Error::NotFile { path: "/r".into() },
                "E_NOT_FILE",
                "/r is not a regular file, move it or delete it (E_NOT_FILE)".to_string(),
            ),
            (
                Error::NotText { path: "/r".into() },
                "E_NOT_TEXT",
                "/r is not UTF-8 text, fix it or delete it (E_NOT_TEXT)".to_string(),
            ),
            (
                Error::FutureMtime { path: "/r".into() },
                "E_RUN_FILE_FUTURE",
                "/r has a modification time in the future, check the system clock and the file time (E_RUN_FILE_FUTURE)".to_string(),
            ),
            (
                Error::RunDay { path: "/r".into() },
                "E_RUN_FILE_DAY",
                "/r does not hold a YYYY-MM-DD day, fix the file or delete it (E_RUN_FILE_DAY)".to_string(),
            ),
            (
                Error::Clock { cause: clock() },
                "E_CLOCK",
                "system clock is before 1970, set the system clock (E_CLOCK): second time provided was later than self".to_string(),
            ),
            (
                Error::NotObject { path: "/s".into(), what: "record of cleaned issues", detail: "expected a JSON object".into() },
                "E_STATE_NOT_OBJECT",
                "/s is not a valid record of cleaned issues. Fix the file, or delete it (the data in it is lost) (E_STATE_NOT_OBJECT): expected a JSON object".to_string(),
            ),
            (
                Error::GhSpawn { target: "o".into(), cause: io::Error::new(io::ErrorKind::NotFound, "no such file") },
                "E_GH_SPAWN",
                "could not run gh for o, gh must be installed and on PATH (E_GH_SPAWN): no such file".to_string(),
            ),
            (
                Error::GhExit { target: "o".into(), status: exit() },
                "E_GH",
                "gh failed for o, see the gh message above (E_GH): exit status: 3".to_string(),
            ),
            (
                Error::GhParse { target: "o".into(), what: "issue list", kind: Category::Syntax, line: 1, column: 1 },
                "E_GH_PARSE",
                "gh output for o is not the expected issue list JSON, update gh and run again (E_GH_PARSE): invalid JSON syntax at line 1 column 1".to_string(),
            ),
            (
                Error::ThreadSpawn { target: "o".into(), cause: io::Error::other("no memory") },
                "E_THREAD_SPAWN",
                "no thread for o, running its gh call alone (E_THREAD_SPAWN): no memory".to_string(),
            ),
            (
                Error::Output { cause: io::Error::other("broken pipe") },
                "E_OUTPUT",
                "could not write the result to stdout, check where stdout goes and free disk space (E_OUTPUT): broken pipe".to_string(),
            ),
        ];
        for (err, code, line) in cases {
            assert_eq!(err.code(), code);
            assert_eq!(err.to_string(), line);
        }
    }

    #[test]
    fn io_advice_follows_the_kind() {
        let advice = |kind| {
            Error::Io {
                path: "/p".into(),
                cause: io::Error::new(kind, "x"),
            }
            .to_string()
        };
        assert_eq!(
            advice(io::ErrorKind::PermissionDenied),
            "could not use /p, check its permissions (E_IO): x"
        );
        assert_eq!(
            advice(io::ErrorKind::StorageFull),
            "could not use /p, free disk space (E_IO): x"
        );
        assert_eq!(
            advice(io::ErrorKind::InvalidData),
            "could not use /p, fix or delete the file (E_IO): x"
        );
        assert_eq!(
            advice(io::ErrorKind::Other),
            "could not use /p, fix the cause and run again (E_IO): x"
        );
    }

    #[test]
    fn json_words_name_each_category() {
        assert_eq!(json_category(Category::Io), "JSON read failed");
        assert_eq!(json_category(Category::Syntax), "invalid JSON syntax");
        assert_eq!(
            json_category(Category::Data),
            "JSON has a value of the wrong type"
        );
        assert_eq!(json_category(Category::Eof), "JSON ends too early");
    }

    #[test]
    fn install_advice_is_only_for_a_missing_gh() {
        let spawn = Error::GhSpawn {
            target: "o".into(),
            cause: io::Error::other("too many open files"),
        };
        assert_eq!(
            spawn.to_string(),
            "could not run gh for o, fix the cause and run again (E_GH_SPAWN): too many open files"
        );
    }

    #[test]
    fn lines_show_the_name_the_caller_passes() {
        let state = Error::NotObject {
            path: "/s".into(),
            what: "record of picks",
            detail: "d".into(),
        };
        assert!(
            state
                .to_string()
                .starts_with("/s is not a valid record of picks. ")
        );
        let rows = Error::GhParse {
            target: "o".into(),
            what: "pull request list",
            kind: Category::Syntax,
            line: 1,
            column: 1,
        };
        assert!(
            rows.to_string()
                .starts_with("gh output for o is not the expected pull request list JSON, ")
        );
    }
}
