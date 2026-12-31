use std::{fmt, path::Path};

/// Every failure of a run. `code` is stable; `Display` is the one stderr line.
#[derive(Debug)]
pub enum Error {
    BadTarget { target: String },
    NoHome,
    Io { path: String, detail: String },
    Clock { detail: String },
    NotObject { path: String },
    Gh { target: String },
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
        write!(f, "cleanup-next-issue-getter: {}", self.code())?;
        match self {
            Error::BadTarget { target } => write!(f, " target={target}: bad target"),
            Error::NoHome => write!(f, ": HOME is not set"),
            Error::Io { path, detail } => write!(f, ": {path}: {detail}"),
            Error::Clock { detail } => write!(f, ": clock: {detail}"),
            Error::NotObject { path } => write!(f, ": {path} is not a JSON object"),
            Error::Gh { target } => write!(f, " target={target}: gh failed"),
            Error::GhParse { target, detail } => write!(f, " target={target}: gh output: {detail}"),
        }
    }
}
