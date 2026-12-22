use std::fmt;
use std::io;

use crate::abi::CueEnd;

// Why a session ended: a code from the header and an English message for a log.
#[derive(Debug)]
pub(crate) struct End {
    pub code: u32,
    pub message: String,
}

impl End {
    pub fn new(code: u32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn disconnected() -> Self {
        Self::new(CueEnd::DISCONNECTED, "disconnected")
    }

    pub fn io(code: u32, what: &str, error: &io::Error) -> Self {
        Self::new(code, format!("{what}: {error}"))
    }
}

impl From<cue_rfb::Error> for End {
    fn from(error: cue_rfb::Error) -> Self {
        Self::new(error.code(), error.to_string())
    }
}

impl fmt::Display for End {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}
