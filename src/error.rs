use std::{fmt, io, path::Path, process::ExitStatus, time::SystemTimeError};

/// Every failure of a run. `code` is stable; `Display` is the one stderr line.
/// `detail` never holds issue data, only error text or a position.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    BadTarget { target: String },
    NoHome,
    Io { path: String, source: io::Error },
    Clock { source: SystemTimeError },
    /// The state file is not one JSON object, which includes not being JSON at all.
    NotObject { path: String, detail: String },
    GhSpawn { target: String, source: io::Error },
    GhExit { target: String, status: ExitStatus },
    GhParse { target: String, source: serde_json::Error },
}

impl Error {
    pub fn io(path: &Path, source: io::Error) -> Self {
        Error::Io { path: path.display().to_string(), source }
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
            Error::Io { path, source } => (format!("could not use {path}"), Some(source.to_string())),
            Error::Clock { .. } => ("system clock is before 1970, set the system clock".to_string(), None),
            Error::NotObject { path, detail } => (
                format!("{path}, today's record of cleaned issues, is not a valid state file, fix it, or delete it to start today's record again (today's recorded outcomes are lost)"),
                Some(detail.clone()),
            ),
            Error::GhSpawn { target, source } => (format!("could not run gh for {target}, gh must be installed and on PATH"), Some(source.to_string())),
            Error::GhExit { target, .. } => (format!("gh failed for {target}, see the gh message above"), None),
            Error::GhParse { target, source } => (
                format!("gh output for {target} is not valid JSON"),
                Some(format!("line {} column {}", source.line(), source.column())),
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
                Error::Io { path: "/p".into(), source: io::Error::new(io::ErrorKind::Other, "denied") },
                "E_IO",
                "could not use /p (E_IO): denied".to_string(),
            ),
            (
                Error::Clock { source: clock() },
                "E_CLOCK",
                "system clock is before 1970, set the system clock (E_CLOCK)".to_string(),
            ),
            (
                Error::NotObject { path: "/s".into(), detail: "expected a JSON object".into() },
                "E_STATE_NOT_OBJECT",
                "/s, today's record of cleaned issues, is not a valid state file, fix it, or delete it to start today's record again (today's recorded outcomes are lost) (E_STATE_NOT_OBJECT): expected a JSON object".to_string(),
            ),
            (
                Error::GhSpawn { target: "o".into(), source: io::Error::new(io::ErrorKind::NotFound, "no such file") },
                "E_GH",
                "could not run gh for o, gh must be installed and on PATH (E_GH): no such file".to_string(),
            ),
            (
                Error::GhExit { target: "o".into(), status: exit() },
                "E_GH",
                "gh failed for o, see the gh message above (E_GH)".to_string(),
            ),
            (
                Error::GhParse { target: "o".into(), source: parse() },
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
