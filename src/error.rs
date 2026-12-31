use std::{fmt, io, path::Path, process::ExitStatus, time::SystemTimeError};

/// Every failure of a run. `code` is stable; `Display` is the one stderr line.
/// `detail` never holds issue data, only error text or a position.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    BadTarget { target: String },
    NoHome,
    Io { path: String, cause: io::Error },
    Clock { cause: SystemTimeError },
    /// The state file is not one JSON object, which includes not being JSON at all.
    NotObject { path: String, detail: String },
    GhSpawn { target: String, cause: io::Error },
    GhExit { target: String, status: ExitStatus },
    GhParse { target: String, cause: serde_json::Error },
}

impl std::error::Error for Error {}

impl Error {
    pub fn io(path: &Path, cause: io::Error) -> Self {
        Error::Io { path: path.display().to_string(), cause }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Error::BadTarget { .. } => "E_BAD_TARGET",
            Error::NoHome => "E_NO_HOME",
            Error::Io { .. } => "E_IO",
            Error::Clock { .. } => "E_CLOCK",
            Error::NotObject { .. } => "E_STATE_NOT_OBJECT",
            Error::GhSpawn { .. } | Error::GhExit { .. } => "E_GH",
            Error::GhParse { .. } => "E_GH_PARSE",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (sentence, detail) = match self {
            Error::BadTarget { target } => (format!("bad target {target:?}, use owner, owner/repo or a GitHub URL"), None),
            Error::NoHome => ("HOME is not set or is empty, set HOME or REIN_PROJECT_CLEANUP_STATE".to_string(), None),
            Error::Io { path, cause } => (format!("could not use {path}"), Some(cause.to_string())),
            Error::Clock { .. } => ("system clock is before 1970, set the system clock".to_string(), None),
            Error::NotObject { path, detail } => (
                format!("{path} is not a valid record of today's cleaned issues. Fix the file, or delete it (today's recorded outcomes are lost)"),
                Some(detail.clone()),
            ),
            Error::GhSpawn { target, cause } => (format!("could not run gh for {target}, gh must be installed and on PATH"), Some(cause.to_string())),
            Error::GhExit { target, status } => (format!("gh failed for {target}, see the gh message above"), Some(status.to_string())),
            Error::GhParse { target, cause } => (
                format!("gh output for {target} is not valid JSON"),
                Some(format!("line {} column {}", cause.line(), cause.column())),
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
    use super::Error;
    use std::{io, process::Command, time::{Duration, UNIX_EPOCH}};

    #[test]
    fn codes_and_lines_are_stable() {
        let clock = || UNIX_EPOCH.duration_since(UNIX_EPOCH + Duration::from_secs(5)).unwrap_err();
        let parse = || serde_json::from_str::<u8>("x").unwrap_err();
        let exit = || Command::new("sh").args(["-c", "exit 3"]).status().unwrap();
        let cases = [
            (Error::BadTarget { target: "x".into() }, "E_BAD_TARGET", "bad target \"x\", use owner, owner/repo or a GitHub URL (E_BAD_TARGET)".to_string()),
            (Error::NoHome, "E_NO_HOME", "HOME is not set or is empty, set HOME or REIN_PROJECT_CLEANUP_STATE (E_NO_HOME)".to_string()),
            (
                Error::Io { path: "/p".into(), cause: io::Error::new(io::ErrorKind::Other, "denied") },
                "E_IO",
                "could not use /p (E_IO): denied".to_string(),
            ),
            (
                Error::Clock { cause: clock() },
                "E_CLOCK",
                "system clock is before 1970, set the system clock (E_CLOCK)".to_string(),
            ),
            (
                Error::NotObject { path: "/s".into(), detail: "expected a JSON object".into() },
                "E_STATE_NOT_OBJECT",
                "/s is not a valid record of today's cleaned issues. Fix the file, or delete it (today's recorded outcomes are lost) (E_STATE_NOT_OBJECT): expected a JSON object".to_string(),
            ),
            (
                Error::GhSpawn { target: "o".into(), cause: io::Error::new(io::ErrorKind::NotFound, "no such file") },
                "E_GH",
                "could not run gh for o, gh must be installed and on PATH (E_GH): no such file".to_string(),
            ),
            (
                Error::GhExit { target: "o".into(), status: exit() },
                "E_GH",
                "gh failed for o, see the gh message above (E_GH): exit status: 3".to_string(),
            ),
            (
                Error::GhParse { target: "o".into(), cause: parse() },
                "E_GH_PARSE",
                "gh output for o is not valid JSON (E_GH_PARSE): line 1 column 1".to_string(),
            ),
        ];
        for (err, code, line) in cases {
            assert_eq!(err.code(), code);
            assert_eq!(err.to_string(), line);
        }
    }
}
