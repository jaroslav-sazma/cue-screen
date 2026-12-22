use std::collections::VecDeque;
use std::fmt;

use rand_core::CryptoRng;
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

use crate::auth::{self, CLIENT_NONCE_LEN, MAX_SERVER_MESSAGE, MAX_USERNAME_LEN};
use crate::messages::{
    AUTO_PASTEBOARD_START, CLIENT_INIT, ENCODING_REKEY, PROTOCOL_VERSION, SECURITY_RSA_SRP,
    SECURITY_SRP, SERVER_BELL, SERVER_FRAMEBUFFER_UPDATE, SERVER_MISC_STATUS,
    SET_ENCRYPTION_INBOUND, SET_ENCRYPTION_REKEY, SET_MODE_CONTROL, VIEWER_INFO,
};
use crate::record::{self, REKEY_LEN, WrapKey};
use crate::server_init::{self, ServerInit};
use crate::session_select::{self, PROMPT_LEN, SessionCommand, SessionPrompt};
use crate::wire::{be_u16, be_u32};
use crate::{Error, Fingerprint, Session, srp};

const MAX_REFUSAL_REASON: usize = 4096;
const MAX_MISC_STATUS: usize = 64;

pub struct Credentials {
    username: String,
    password: Zeroizing<Vec<u8>>,
}

impl Credentials {
    pub fn new(username: impl Into<String>, password: Zeroizing<String>) -> Self {
        Self {
            username: username.into(),
            password: Zeroizing::new(password.as_bytes().to_vec()),
        }
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionChoice {
    OwnSession,
    ShareConsole,
}

impl SessionChoice {
    fn command(self) -> SessionCommand {
        match self {
            Self::OwnSession => SessionCommand::OwnSession,
            Self::ShareConsole => SessionCommand::ShareConsole,
        }
    }
}

#[derive(Debug)]
pub struct Config {
    pub credentials: Credentials,
    pub session: SessionChoice,
    pub pinned_key: Option<Fingerprint>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Phase {
    Version,
    SecurityTypes,
    ServerKey,
    Challenge,
    ServerProof,
    SecurityResult,
    ServerInit,
    SessionPrompt,
    SessionAnswer,
    Rekey,
    Reconnect,
    Established,
    Failed,
}

impl fmt::Display for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Version => "the version exchange",
            Self::SecurityTypes => "the choice of login",
            Self::ServerKey => "the request for the Mac's key",
            Self::Challenge => "the login challenge",
            Self::ServerProof => "the Mac's proof",
            Self::SecurityResult => "the login result",
            Self::ServerInit => "ServerInit",
            Self::SessionPrompt => "the session-select prompt",
            Self::SessionAnswer => "the session request",
            Self::Rekey => "the start of encryption",
            Self::Reconnect => "the reconnection for a session of your own",
            Self::Established => "the session",
            Self::Failed => "a failed handshake",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Progress {
    Continue,
    Reconnect,
    Established,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum Event {
    SecurityTypes(Vec<u8>),
    ServerKey(Fingerprint),
    ServerVerified,
    ServerInit(ServerInit),
    SessionPrompt(SessionPrompt),
    SessionRequested(SessionCommand),
    SessionAccepted { word: u16 },
    MiscStatus(Option<u16>),
    Bell,
    EncryptionStarted { generation: u32 },
}

pub struct Output {
    pub bytes: Vec<u8>,
    pub label: &'static str,
    pub sensitive: bool,
}

impl fmt::Debug for Output {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Output")
            .field("label", &self.label)
            .field("len", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if self.sensitive {
            self.bytes.zeroize();
        }
    }
}

enum State {
    Version,
    SecurityTypes,
    ServerKey,
    Challenge,
    ServerProof(Zeroizing<[u8; srp::HASH_LEN]>),
    SecurityResult,
    ServerInit,
    SessionPrompt,
    SessionAnswer,
    Rekey,
    Reconnect,
    Established(Box<Session>),
    Failed,
}

pub struct Connector<R> {
    rng: R,
    credentials: Credentials,
    session: SessionChoice,
    pinned_key: Option<Fingerprint>,
    second_connection: bool,
    state: State,
    input: Vec<u8>,
    output: VecDeque<Output>,
    events: VecDeque<Event>,
    fingerprint: Option<Fingerprint>,
    password_key: Option<srp::PasswordKey>,
    wrap: Option<WrapKey>,
    server_init: Option<ServerInit>,
}

impl<R: CryptoRng> Connector<R> {
    pub fn new(config: Config, rng: R) -> Result<Self, Error> {
        let username = config.credentials.username.as_str();
        if username.is_empty() || username.len() > MAX_USERNAME_LEN {
            return Err(Error::InvalidInput(
                "the user name must be 1 to 234 bytes long",
            ));
        }
        Ok(Self {
            rng,
            credentials: config.credentials,
            session: config.session,
            pinned_key: config.pinned_key,
            second_connection: false,
            state: State::Version,
            input: Vec::new(),
            output: VecDeque::new(),
            events: VecDeque::new(),
            fingerprint: None,
            password_key: None,
            wrap: None,
            server_init: None,
        })
    }

    // Starts over on a new connection after `Progress::Reconnect`: Apple's viewer logs in again
    // before it sends the credentials of a session of its own. The PBKDF2 result is reused when
    // the Mac sends the same salt, and the Mac must present the same key.
    pub fn reconnect(self) -> Result<Self, Error> {
        if !matches!(self.state, State::Reconnect) {
            return Err(Error::InvalidInput(
                "only a connector waiting to reconnect can reconnect",
            ));
        }
        Ok(Self {
            rng: self.rng,
            credentials: self.credentials,
            session: self.session,
            pinned_key: self.pinned_key.or(self.fingerprint),
            second_connection: true,
            state: State::Version,
            input: Vec::new(),
            output: VecDeque::new(),
            events: VecDeque::new(),
            fingerprint: None,
            password_key: self.password_key,
            wrap: None,
            server_init: None,
        })
    }

    pub fn feed(&mut self, data: &[u8]) -> Result<Progress, Error> {
        if matches!(self.state, State::Failed) {
            return Err(Error::Failed);
        }
        let mut input = std::mem::take(&mut self.input);
        input.extend_from_slice(data);
        let mut at = 0;
        let result = loop {
            match self.step(&input[at..]) {
                Ok(0) => break Ok(()),
                Ok(consumed) => at += consumed,
                Err(error) => break Err(error),
            }
        };
        input.drain(..at);
        self.input = input;
        if result.is_err() {
            // Output queued earlier in this call, such as SetEncryption(2), must not reach a
            // caller that still drains the queue after the failure.
            self.output.clear();
        }
        result.map(|()| match self.state {
            State::Reconnect => Progress::Reconnect,
            State::Established(_) => Progress::Established,
            _ => Progress::Continue,
        })
    }

    pub fn closed(&mut self) -> Error {
        let phase = self.phase();
        self.state = State::Failed;
        match phase {
            Phase::SessionAnswer => Error::SessionRefused,
            phase => Error::Closed(phase),
        }
    }

    pub fn poll_output(&mut self) -> Option<Output> {
        self.output.pop_front()
    }

    pub fn poll_event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    pub fn phase(&self) -> Phase {
        match self.state {
            State::Version => Phase::Version,
            State::SecurityTypes => Phase::SecurityTypes,
            State::ServerKey => Phase::ServerKey,
            State::Challenge => Phase::Challenge,
            State::ServerProof(_) => Phase::ServerProof,
            State::SecurityResult => Phase::SecurityResult,
            State::ServerInit => Phase::ServerInit,
            State::SessionPrompt => Phase::SessionPrompt,
            State::SessionAnswer => Phase::SessionAnswer,
            State::Rekey => Phase::Rekey,
            State::Reconnect => Phase::Reconnect,
            State::Established(_) => Phase::Established,
            State::Failed => Phase::Failed,
        }
    }

    pub fn fingerprint(&self) -> Option<Fingerprint> {
        self.fingerprint
    }

    pub fn server_init(&self) -> Option<&ServerInit> {
        self.server_init.as_ref()
    }

    pub fn finish(mut self) -> Result<Session, Error> {
        if !self.output.is_empty() {
            return Err(Error::InvalidInput(
                "every output must be written before the session is taken",
            ));
        }
        match std::mem::replace(&mut self.state, State::Failed) {
            State::Established(session) => Ok(*session),
            _ => Err(Error::InvalidInput("the handshake has not finished")),
        }
    }

    fn send(&mut self, bytes: Vec<u8>, label: &'static str) {
        self.output.push_back(Output {
            bytes,
            label,
            sensitive: false,
        });
    }

    fn step(&mut self, input: &[u8]) -> Result<usize, Error> {
        let state = std::mem::replace(&mut self.state, State::Failed);
        let (consumed, next) = self.advance(state, input)?;
        self.state = next;
        Ok(consumed)
    }

    fn advance(&mut self, state: State, input: &[u8]) -> Result<(usize, State), Error> {
        match state {
            State::Version => self.version(input),
            State::SecurityTypes => self.security_types(input),
            State::ServerKey => self.server_key(input),
            State::Challenge => self.challenge(input),
            State::ServerProof(expected) => self.server_proof(input, expected),
            State::SecurityResult => self.security_result(input),
            State::ServerInit => self.server_init_message(input),
            State::SessionPrompt => self.session_prompt(input),
            State::SessionAnswer => self.session_answer(input),
            State::Rekey => self.rekey(input),
            State::Reconnect => Ok((input.len(), State::Reconnect)),
            State::Established(mut session) => {
                session.decrypt(input)?;
                Ok((input.len(), State::Established(session)))
            }
            State::Failed => Err(Error::Failed),
        }
    }

    fn version(&mut self, input: &[u8]) -> Result<(usize, State), Error> {
        let len = PROTOCOL_VERSION.len();
        if !PROTOCOL_VERSION.starts_with(&input[..input.len().min(4)]) {
            return Err(Error::UnsupportedServer(
                String::from_utf8_lossy(&input[..input.len().min(len)]).into(),
            ));
        }
        let Some(banner) = input.get(..len) else {
            return Ok((0, State::Version));
        };
        if banner != PROTOCOL_VERSION {
            return Err(Error::UnsupportedServer(
                String::from_utf8_lossy(banner).into(),
            ));
        }
        self.send(PROTOCOL_VERSION.to_vec(), "ProtocolVersion");
        Ok((len, State::SecurityTypes))
    }

    fn security_types(&mut self, input: &[u8]) -> Result<(usize, State), Error> {
        let Some(&count) = input.first() else {
            return Ok((0, State::SecurityTypes));
        };
        if count == 0 {
            let Some(len) = input.get(1..5).map(|b| be_u32(b) as usize) else {
                return Ok((0, State::SecurityTypes));
            };
            if len > MAX_REFUSAL_REASON {
                return Err(Error::protocol(format!(
                    "the Mac's refusal claims {len} bytes"
                )));
            }
            let Some(reason) = input.get(5..5 + len) else {
                return Ok((0, State::SecurityTypes));
            };
            return Err(Error::ServerRefused(String::from_utf8_lossy(reason).into()));
        }
        let Some(types) = input.get(1..1 + usize::from(count)) else {
            return Ok((0, State::SecurityTypes));
        };
        self.events.push_back(Event::SecurityTypes(types.to_vec()));
        if !types.contains(&SECURITY_RSA_SRP) || !types.contains(&SECURITY_SRP) {
            return Err(Error::UnsupportedSecurity {
                offered: types.to_vec(),
            });
        }
        self.send(auth::key_request(), "SecurityType 33 with the key request");
        Ok((1 + types.len(), State::ServerKey))
    }

    fn server_key(&mut self, input: &[u8]) -> Result<(usize, State), Error> {
        let Some(message) = length_prefixed(input, "the Mac's key")? else {
            return Ok((0, State::ServerKey));
        };
        let der = auth::server_key_der(message)?;
        let offered = Fingerprint::of_der(der);
        self.events.push_back(Event::ServerKey(offered));
        if let Some(pinned) = self.pinned_key
            && pinned != offered
        {
            return Err(Error::PinnedKeyMismatch { pinned, offered });
        }
        let key = auth::parse_server_key(der)?;
        self.fingerprint = Some(offered);
        let envelope = auth::identity_envelope(&key, &mut self.rng, &self.credentials.username)?;
        self.send(envelope, "the user name sealed to the Mac's key");
        Ok((4 + message.len(), State::Challenge))
    }

    fn challenge(&mut self, input: &[u8]) -> Result<(usize, State), Error> {
        let Some(message) = length_prefixed(input, "the SRP challenge")? else {
            return Ok((0, State::Challenge));
        };
        let challenge = auth::parse_challenge(message)?;
        if !self
            .password_key
            .as_ref()
            .is_some_and(|key| key.fits(&challenge))
        {
            self.password_key = Some(srp::PasswordKey::derive(
                &self.credentials.password,
                &challenge.salt,
                challenge.iterations,
            ));
        }
        let password_key = self.password_key.as_ref().expect("derived above");
        let mut secret = Zeroizing::new([0u8; srp::HASH_LEN]);
        self.rng.fill_bytes(secret.as_mut_slice());
        let proof = srp::prove(&challenge, password_key, &secret)?;
        let mut nonce = [0u8; CLIENT_NONCE_LEN];
        self.rng.fill_bytes(&mut nonce);
        self.send(
            auth::proof_envelope(&proof, &challenge.options, &nonce),
            "the SRP proof",
        );
        self.wrap = Some(record::wrap_key(proof.session_key.as_slice()));
        Ok((4 + message.len(), State::ServerProof(proof.server_proof)))
    }

    fn server_proof(
        &mut self,
        input: &[u8],
        expected: Zeroizing<[u8; srp::HASH_LEN]>,
    ) -> Result<(usize, State), Error> {
        let Some(message) = length_prefixed(input, "the Mac's SRP proof")? else {
            return Ok((0, State::ServerProof(expected)));
        };
        // Four zero bytes read as SecurityResult OK: a server that skips the proof altogether.
        if message.is_empty() {
            return Err(Error::ServerNotAuthenticated);
        }
        let proof = auth::parse_server_proof(message)?;
        if !bool::from(proof.ct_eq(expected.as_slice())) {
            return Err(Error::ServerNotAuthenticated);
        }
        self.events.push_back(Event::ServerVerified);
        Ok((4 + message.len(), State::SecurityResult))
    }

    fn security_result(&mut self, input: &[u8]) -> Result<(usize, State), Error> {
        let Some(result) = input.get(..4).map(be_u32) else {
            return Ok((0, State::SecurityResult));
        };
        if result != 0 {
            return Err(Error::AccessDenied);
        }
        self.send(vec![CLIENT_INIT], "ClientInit");
        Ok((4, State::ServerInit))
    }

    fn server_init_message(&mut self, input: &[u8]) -> Result<(usize, State), Error> {
        let Some(name_len) = input.get(20..24).map(|b| be_u32(b) as usize) else {
            return Ok((0, State::ServerInit));
        };
        if name_len > server_init::MAX_NAME_LEN {
            return Err(Error::protocol(format!(
                "ServerInit claims a {name_len}-byte name"
            )));
        }
        let len = server_init::HEADER_LEN + name_len;
        let Some(message) = input.get(..len) else {
            return Ok((0, State::ServerInit));
        };
        let init = ServerInit::parse(message)?;
        let prompt_follows = init.flags.session_select_follows();
        self.server_init = Some(init.clone());
        self.events.push_back(Event::ServerInit(init));
        if prompt_follows {
            return Ok((len, State::SessionPrompt));
        }
        self.send_prelude();
        Ok((len, State::Rekey))
    }

    fn session_prompt(&mut self, input: &[u8]) -> Result<(usize, State), Error> {
        let Some(bytes) = input.first_chunk::<PROMPT_LEN>() else {
            return Ok((0, State::SessionPrompt));
        };
        let prompt = SessionPrompt::parse(bytes)?;
        let command = self.session.command();
        let offered = prompt.offers(command);
        let console_reply =
            (command == SessionCommand::ShareConsole).then(|| prompt.share_console_reply());
        self.events.push_back(Event::SessionPrompt(prompt));
        if !offered {
            return Err(Error::SessionNotOffered(command));
        }
        match console_reply {
            Some(reply) => {
                self.send(reply, "SessionSelect: share the console");
                self.events
                    .push_back(Event::SessionRequested(SessionCommand::ShareConsole));
            }
            None => {
                let credentials = &self.credentials;
                session_select::check_own_session_credentials(
                    &credentials.username,
                    &credentials.password,
                )?;
                if !self.second_connection {
                    return Ok((PROMPT_LEN, State::Reconnect));
                }
                let wrap = self.wrap.as_ref().expect("set with the proof");
                let mut reply = session_select::own_session_reply(
                    wrap,
                    &credentials.username,
                    &credentials.password,
                )?;
                self.output.push_back(Output {
                    bytes: std::mem::take(&mut *reply),
                    label: "SessionSelect: a session of your own",
                    sensitive: true,
                });
                self.events
                    .push_back(Event::SessionRequested(SessionCommand::OwnSession));
            }
        }
        Ok((PROMPT_LEN, State::SessionAnswer))
    }

    // A Mac that refuses the request closes the connection instead.
    fn session_answer(&mut self, input: &[u8]) -> Result<(usize, State), Error> {
        let Some((len, word)) = session_select::acknowledgement(input)? else {
            return Ok((0, State::SessionAnswer));
        };
        self.events.push_back(Event::SessionAccepted { word });
        self.send_prelude();
        Ok((len, State::Rekey))
    }

    fn send_prelude(&mut self) {
        self.send(VIEWER_INFO.to_vec(), "ViewerInfo");
        self.send(SET_MODE_CONTROL.to_vec(), "SetMode(control)");
        self.send(AUTO_PASTEBOARD_START.to_vec(), "AutoPasteboard(start)");
        self.send(SET_ENCRYPTION_REKEY.to_vec(), "SetEncryption(1)");
    }

    // Only Bell and MiscStatus may come unasked before the rekey; everything after the rekey
    // rectangle is already ciphertext.
    fn rekey(&mut self, input: &[u8]) -> Result<(usize, State), Error> {
        let Some(&message_type) = input.first() else {
            return Ok((0, State::Rekey));
        };
        match message_type {
            SERVER_BELL => {
                self.events.push_back(Event::Bell);
                Ok((1, State::Rekey))
            }
            SERVER_MISC_STATUS => {
                let Some(len) = input.get(2..4).map(|b| usize::from(be_u16(b))) else {
                    return Ok((0, State::Rekey));
                };
                if len > MAX_MISC_STATUS {
                    return Err(Error::protocol(format!("a MiscStatus claims {len} bytes")));
                }
                let Some(body) = input.get(4..4 + len) else {
                    return Ok((0, State::Rekey));
                };
                let command = body.get(2..4).map(be_u16);
                self.events.push_back(Event::MiscStatus(command));
                Ok((4 + len, State::Rekey))
            }
            SERVER_FRAMEBUFFER_UPDATE => {
                let Some(rects) = input.get(2..4).map(be_u16) else {
                    return Ok((0, State::Rekey));
                };
                if rects == 0 {
                    return Ok((4, State::Rekey));
                }
                if rects != 1 {
                    return Err(Error::protocol(format!(
                        "the Mac sent {rects} rectangles before encryption, not the one rekey"
                    )));
                }
                let Some(encoding) = input.get(12..16).map(|b| be_u32(b) as i32) else {
                    return Ok((0, State::Rekey));
                };
                if encoding != ENCODING_REKEY {
                    return Err(Error::protocol(format!(
                        "the Mac sent encoding {encoding} before encryption, not the rekey"
                    )));
                }
                if input[4..12].iter().any(|&b| b != 0) {
                    return Err(Error::protocol(
                        "the rekey rectangle has a position or a size",
                    ));
                }
                let Some(body) = input.get(16..16 + REKEY_LEN) else {
                    return Ok((0, State::Rekey));
                };
                let wrap = self.wrap.as_ref().expect("set with the proof");
                let (generation, keys) =
                    record::unwrap_rekey(wrap, body.try_into().expect("REKEY_LEN bytes"));
                if generation != 1 {
                    return Err(Error::protocol(format!(
                        "the first rekey has the generation {generation}, not 1"
                    )));
                }
                let mut session = Box::new(Session::new(&keys));
                self.send(SET_ENCRYPTION_INBOUND.to_vec(), "SetEncryption(2)");
                self.events
                    .push_back(Event::EncryptionStarted { generation });
                session.decrypt(&input[16 + REKEY_LEN..])?;
                Ok((input.len(), State::Established(session)))
            }
            other => Err(Error::protocol(format!(
                "the Mac sent message type {other:#04x} before encryption"
            ))),
        }
    }
}

fn length_prefixed<'a>(input: &'a [u8], what: &str) -> Result<Option<&'a [u8]>, Error> {
    let Some(prefix) = input.get(..4) else {
        return Ok(None);
    };
    let len = be_u32(prefix) as usize;
    if len > MAX_SERVER_MESSAGE {
        return Err(Error::protocol(format!("{what} claims {len} bytes")));
    }
    Ok(input.get(4..4 + len))
}
