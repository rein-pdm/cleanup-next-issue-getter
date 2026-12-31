use std::{fmt, path::Path};

/// Every failure of a run. `code` is stable; `Display` is the one stderr line.
/// `detail` never holds issue data, only error text or a position.
#[derive(Debug)]
pub enum Error {
    BadTarget { target: String },
    NoHome,
    Io { path: String, detail: String },
    Clock { detail: String },
    NotObject { path: String, detail: String },
    Gh { target: String, detail: String },
    GhParse { target: String, detail: String },
}

impl Error {
    pub fn io(path: &Path, e: impl fmt::Display) -> Self {
        Error::Io { path: path.display().to_string(), detail: e.to_string() }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Error::BadTarget { .. } => "E_BAD_TARGET",
            Error::NoHome => "E_NO_HOME",
            Error::Io { .. } => "E_IO",
            Error::Clock { .. } => "E_CLOCK",
            Error::NotObject { .. } => "E_STATE_NOT_OBJECT",
            Error::Gh { .. } => "E_GH",
            Error::GhParse { .. } => "E_GH_PARSE",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (sentence, detail) = match self {
            Error::BadTarget { target } => (format!("bad target {target}"), None),
            Error::NoHome => ("HOME is not set or is empty".to_string(), None),
            Error::Io { path, detail } => (format!("could not use {path}"), Some(detail)),
            Error::Clock { detail } => ("system clock is before 1970".to_string(), Some(detail)),
            Error::NotObject { path, detail } => (format!("{path} is not a valid state file"), Some(detail)),
            Error::Gh { target, detail } => (format!("could not run gh for {target}"), Some(detail)),
            Error::GhParse { target, detail } => (format!("gh output for {target} is not valid JSON"), Some(detail)),
        };
        write!(f, "cleanup-next-issue-getter: {sentence} ({})", self.code())?;
        match detail {
            Some(d) => write!(f, ": {d}"),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn codes_and_lines_are_stable() {
        let cases = [
            (Error::BadTarget { target: "x".into() }, "E_BAD_TARGET", "cleanup-next-issue-getter: bad target x (E_BAD_TARGET)"),
            (Error::NoHome, "E_NO_HOME", "cleanup-next-issue-getter: HOME is not set or is empty (E_NO_HOME)"),
            (
                Error::Io { path: "/p".into(), detail: "denied".into() },
                "E_IO",
                "cleanup-next-issue-getter: could not use /p (E_IO): denied",
            ),
            (
                Error::Clock { detail: "early".into() },
                "E_CLOCK",
                "cleanup-next-issue-getter: system clock is before 1970 (E_CLOCK): early",
            ),
            (
                Error::NotObject { path: "/s".into(), detail: "expected a JSON object".into() },
                "E_STATE_NOT_OBJECT",
                "cleanup-next-issue-getter: /s is not a valid state file (E_STATE_NOT_OBJECT): expected a JSON object",
            ),
            (
                Error::Gh { target: "o".into(), detail: "exit status: 1".into() },
                "E_GH",
                "cleanup-next-issue-getter: could not run gh for o (E_GH): exit status: 1",
            ),
            (
                Error::GhParse { target: "o".into(), detail: "line 1 column 5".into() },
                "E_GH_PARSE",
                "cleanup-next-issue-getter: gh output for o is not valid JSON (E_GH_PARSE): line 1 column 5",
            ),
        ];
        for (err, code, line) in cases {
            assert_eq!(err.code(), code);
            assert_eq!(err.to_string(), line);
        }
    }
}
