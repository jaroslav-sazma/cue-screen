use crate::{Fingerprint, Phase, SessionCommand};

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("the server does not speak RFB 003.889, the protocol of macOS Screen Sharing ({0:?})")]
    UnsupportedServer(String),

    #[error("the Mac turned the connection away: {0:?}")]
    ServerRefused(String),

    #[error(
        "the Mac offers no login this client accepts (security types {offered:?}); only type 33 \
         with SRP is used, which the Mac offers only while it also lists type 36"
    )]
    UnsupportedSecurity { offered: Vec<u8> },

    #[error("the Mac presented the key {offered}, not the pinned key {pinned}")]
    PinnedKeyMismatch {
        pinned: Fingerprint,
        offered: Fingerprint,
    },

    // The Mac answers a wrong password and an account without Screen Sharing permission alike.
    #[error(
        "the login was refused: the user name or password is wrong, or the account may not use \
         Screen Sharing on that Mac; the Mac does not say which"
    )]
    AuthenticationFailed,

    #[error(
        "the Mac proved that the password is right and then refused the login: the account may \
         not use Screen Sharing on that Mac"
    )]
    AccessDenied,

    #[error(
        "the server could not prove that it knows the account's password, so it is not the Mac \
         it claims to be"
    )]
    ServerNotAuthenticated,

    #[error("the Mac does not offer {0}")]
    SessionNotOffered(SessionCommand),

    #[error("the Mac refused the session: its user declined, or it rejected the request")]
    SessionRefused,

    #[error("the Mac changed the session keys without being asked to")]
    UnrequestedRekey,

    #[error("the session reached the 2^32 records its integrity check can count")]
    RecordLimit,

    #[error("{0}")]
    InvalidInput(&'static str),

    #[error("the connection closed during {0}")]
    Closed(Phase),

    #[error("protocol violation: {0}")]
    Protocol(String),

    #[error("the connection already failed and cannot be used")]
    Failed,
}

impl Error {
    // Stable across releases, for callers across an FFI boundary; a new variant takes a new number.
    pub fn code(&self) -> u32 {
        match self {
            Self::UnsupportedServer(_) => 1,
            Self::ServerRefused(_) => 2,
            Self::UnsupportedSecurity { .. } => 3,
            Self::PinnedKeyMismatch { .. } => 4,
            Self::AuthenticationFailed => 5,
            Self::AccessDenied => 6,
            Self::ServerNotAuthenticated => 7,
            Self::SessionRefused => 8,
            Self::UnrequestedRekey => 9,
            Self::InvalidInput(_) => 10,
            Self::Closed(_) => 11,
            Self::Protocol(_) => 12,
            Self::Failed => 13,
            Self::SessionNotOffered(_) => 14,
            Self::RecordLimit => 15,
        }
    }

    pub(crate) fn protocol(message: impl Into<String>) -> Self {
        Self::Protocol(message.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_fixed_and_distinct() {
        let fingerprint = Fingerprint::from([0; 32]);
        let errors = [
            Error::UnsupportedServer(String::new()),
            Error::ServerRefused(String::new()),
            Error::UnsupportedSecurity { offered: vec![] },
            Error::PinnedKeyMismatch {
                pinned: fingerprint,
                offered: fingerprint,
            },
            Error::AuthenticationFailed,
            Error::AccessDenied,
            Error::ServerNotAuthenticated,
            Error::SessionRefused,
            Error::UnrequestedRekey,
            Error::InvalidInput(""),
            Error::Closed(Phase::Version),
            Error::protocol(""),
            Error::Failed,
            Error::SessionNotOffered(SessionCommand::OwnSession),
            Error::RecordLimit,
        ];
        let codes: Vec<u32> = errors.iter().map(Error::code).collect();
        assert_eq!(codes, (1..=15).collect::<Vec<u32>>());
    }

    #[test]
    fn a_refusal_from_the_mac_cannot_drive_the_terminal() {
        let text = Error::ServerRefused("busy\u{1b}[2J\n".into()).to_string();
        assert!(!text.chars().any(char::is_control), "{text}");
    }
}
