use std::fmt;

use zeroize::Zeroizing;

use crate::Error;
use crate::record::{WrapKey, encrypt_ecb};

pub(crate) const PROMPT_LEN: usize = 76;
const PROMPT_MAGIC: [u8; 4] = [0x00, 0x4a, 0x00, 0x01];
const CONSOLE_USER_AT: usize = 0x0c;
const SHARE_CONSOLE_LEN: usize = 72;
const OWN_SESSION_LEN: usize = 200;
const FIELD_LEN: usize = 64;
const USER_FIELD_AT: usize = 0x48;
const PASSWORD_FIELD_AT: usize = 0x88;
const MAX_ACKNOWLEDGEMENT: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionCommand {
    ShareConsole = 0,
    OwnSession = 2,
}

impl fmt::Display for SessionCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ShareConsole => "sharing the console",
            Self::OwnSession => "a session of the account's own",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionPrompt {
    pub flags: u32,
    console_user: Vec<u8>,
}

impl SessionPrompt {
    pub fn parse(prompt: &[u8; PROMPT_LEN]) -> Result<Self, Error> {
        if prompt[..4] != PROMPT_MAGIC {
            return Err(Error::protocol(
                "the session-select prompt does not start as documented",
            ));
        }
        let flags = u32::from_be_bytes([prompt[4], prompt[5], prompt[6], prompt[7]]);
        let name = &prompt[CONSOLE_USER_AT..];
        let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
        Ok(Self {
            flags,
            console_user: name[..end].to_vec(),
        })
    }

    pub fn offers(&self, command: SessionCommand) -> bool {
        self.flags >> (command as u32) & 1 != 0
    }

    pub fn console_user(&self) -> Option<String> {
        (!self.console_user.is_empty()).then(|| String::from_utf8_lossy(&self.console_user).into())
    }

    pub(crate) fn share_console_reply(&self) -> Vec<u8> {
        let mut body = vec![0u8; SHARE_CONSOLE_LEN];
        body[..2].copy_from_slice(&2u16.to_be_bytes());
        body[6] = SessionCommand::ShareConsole as u8;
        let name = &self.console_user[..self.console_user.len().min(SHARE_CONSOLE_LEN - 9)];
        body[8..8 + name.len()].copy_from_slice(name);
        framed(&body)
    }
}

pub(crate) fn check_own_session_credentials(username: &str, password: &[u8]) -> Result<(), Error> {
    if username.len() >= FIELD_LEN || username.contains('\0') {
        return Err(Error::InvalidInput(
            "a session of your own needs a user name of at most 63 bytes without NUL",
        ));
    }
    if password.len() >= FIELD_LEN || password.contains(&0) {
        return Err(Error::InvalidInput(
            "a session of your own needs a password of at most 63 bytes without NUL",
        ));
    }
    Ok(())
}

pub(crate) fn own_session_reply(
    wrap: &WrapKey,
    username: &str,
    password: &[u8],
) -> Result<Zeroizing<Vec<u8>>, Error> {
    check_own_session_credentials(username, password)?;
    let mut body = Zeroizing::new(vec![0u8; OWN_SESSION_LEN]);
    body[..2].copy_from_slice(&2u16.to_be_bytes());
    body[6] = SessionCommand::OwnSession as u8;
    body[USER_FIELD_AT..USER_FIELD_AT + username.len()].copy_from_slice(username.as_bytes());
    body[PASSWORD_FIELD_AT..PASSWORD_FIELD_AT + password.len()].copy_from_slice(password);
    encrypt_ecb(
        wrap,
        &mut body[USER_FIELD_AT..PASSWORD_FIELD_AT + FIELD_LEN],
    );
    Ok(Zeroizing::new(framed(&body)))
}

// Framed like the prompt: a length, then a body that starts with a word the Mac sets to 1. Macs
// on macOS 27 send an 80-byte body that is otherwise zero.
pub(crate) fn acknowledgement(input: &[u8]) -> Result<Option<(usize, u16)>, Error> {
    let Some(len) = input
        .first_chunk::<2>()
        .map(|b| usize::from(u16::from_be_bytes(*b)))
    else {
        return Ok(None);
    };
    if !(2..=MAX_ACKNOWLEDGEMENT).contains(&len) {
        return Err(Error::protocol(format!(
            "the Mac acknowledged the session request with a {len}-byte body"
        )));
    }
    Ok(input
        .get(2..2 + len)
        .map(|body| (2 + len, u16::from_be_bytes([body[0], body[1]]))))
}

fn framed(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + body.len());
    crate::wire::put_u16(&mut out, body.len());
    out.extend_from_slice(body);
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::srp::tests::vector;

    pub(crate) fn prompt(flags: u32, console_user: &str) -> [u8; PROMPT_LEN] {
        let mut prompt = [0u8; PROMPT_LEN];
        prompt[..4].copy_from_slice(&PROMPT_MAGIC);
        prompt[4..8].copy_from_slice(&flags.to_be_bytes());
        prompt[CONSOLE_USER_AT..CONSOLE_USER_AT + console_user.len()]
            .copy_from_slice(console_user.as_bytes());
        prompt
    }

    #[test]
    fn parses_the_prompt() {
        let parsed = SessionPrompt::parse(&prompt(0b101, "carol")).unwrap();
        assert_eq!(parsed.console_user().as_deref(), Some("carol"));
        assert!(parsed.offers(SessionCommand::ShareConsole));
        assert!(parsed.offers(SessionCommand::OwnSession));
        let parsed = SessionPrompt::parse(&prompt(0b001, "")).unwrap();
        assert_eq!(parsed.console_user(), None);
        assert!(!parsed.offers(SessionCommand::OwnSession));
        let full = SessionPrompt::parse(
            &[[0, 0x4a, 0, 1].as_slice(), &[b'x'; 72]]
                .concat()
                .try_into()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(full.console_user().unwrap().len(), 64);
        let mut wrong = prompt(1, "carol");
        wrong[1] = 0x4b;
        assert!(SessionPrompt::parse(&wrong).is_err());
    }

    #[test]
    fn asks_to_share_the_console_with_the_name_the_prompt_gave() {
        let reply = SessionPrompt::parse(&prompt(1, "carol"))
            .unwrap()
            .share_console_reply();
        let mut expected = vec![0, 72, 0, 2, 0, 0, 0, 0, 0, 0];
        expected.extend_from_slice(b"carol");
        expected.resize(74, 0);
        assert_eq!(reply, expected);
        let long = SessionPrompt::parse(
            &[[0, 0x4a, 0, 1].as_slice(), &[b'x'; 72]]
                .concat()
                .try_into()
                .unwrap(),
        )
        .unwrap()
        .share_console_reply();
        assert_eq!(long.len(), 74);
        assert_eq!(&long[10..73], &[b'x'; 63]);
        assert_eq!(long[73], 0);
    }

    #[test]
    fn asks_for_an_own_session_as_an_independent_implementation_does() {
        let wrap: WrapKey = Zeroizing::new(vector("srp_wrap").try_into().unwrap());
        let user = String::from_utf8(vector("ss_user")).unwrap();
        let reply = own_session_reply(&wrap, &user, &vector("ss_password")).unwrap();
        assert_eq!(reply.as_slice(), vector("ss_wire").as_slice());
    }

    #[test]
    fn reads_the_acknowledgement_as_framed() {
        let mut live = vec![0x00, 0x50, 0x00, 0x01];
        live.resize(82, 0);
        live.push(0x02);
        assert_eq!(acknowledgement(&live).unwrap(), Some((82, 1)));
        assert_eq!(acknowledgement(&live[..81]).unwrap(), None);
        assert_eq!(acknowledgement(&live[..1]).unwrap(), None);
        assert!(acknowledgement(&[0, 1, 0]).is_err());
        assert!(acknowledgement(&[1, 1]).is_err());
    }

    #[test]
    fn refuses_credentials_that_do_not_fit_the_fields() {
        let wrap: WrapKey = Zeroizing::new([0; 16]);
        assert!(own_session_reply(&wrap, &"u".repeat(63), &[b'p'; 63]).is_ok());
        assert!(own_session_reply(&wrap, &"u".repeat(64), b"p").is_err());
        assert!(own_session_reply(&wrap, "u", &[b'p'; 64]).is_err());
        assert!(own_session_reply(&wrap, "u\0", b"p").is_err());
        assert!(own_session_reply(&wrap, "u", b"p\0").is_err());
    }
}
