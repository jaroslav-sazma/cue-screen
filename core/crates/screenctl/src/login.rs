use std::fmt;
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use cue_rfb::{
    Config, Connector, Credentials, Event, Phase, Progress, ServerInit, Session, SessionChoice,
    SessionCommand, SessionPrompt,
};
use getrandom::SysRng;
use rand_core::UnwrapErr;
use socket2::SockRef;
use zeroize::Zeroizing;

use crate::args::LoginOptions;
use crate::known_servers::{self, KnownServers};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const READ_TIMEOUT: Duration = Duration::from_secs(15);
// The Mac answers a session request once its user accepts it or the new session is up.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);

type Rng = UnwrapErr<SysRng>;

pub enum Failure {
    Io(&'static str, io::Error),
    Protocol(cue_rfb::Error),
    Timeout(Phase, Duration),
    Pins(io::Error),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(what, error) => write!(f, "{what}: {error}"),
            Self::Protocol(error @ cue_rfb::Error::PinnedKeyMismatch { .. }) => write!(
                f,
                "{error}.\nThe Mac's key changed, or another machine answers in its place. If \
                 you know why the key changed, run the command again with --forget-key."
            ),
            Self::Protocol(error) => write!(f, "{error}"),
            Self::Timeout(phase, after) => {
                write!(
                    f,
                    "the Mac did not answer within {} s during {phase}",
                    after.as_secs()
                )
            }
            Self::Pins(error) => write!(f, "the pinned keys could not be read or written: {error}"),
        }
    }
}

impl From<cue_rfb::Error> for Failure {
    fn from(error: cue_rfb::Error) -> Self {
        Self::Protocol(error)
    }
}

pub struct LoggedIn {
    pub connection: Connection,
    pub session: Session,
    pub server_init: ServerInit,
}

// Logs in, starts the record layer and pins the Mac's key on the first successful login.
pub fn log_in(options: &LoginOptions) -> Result<LoggedIn, Failure> {
    let user = match &options.user {
        Some(user) => user.clone(),
        None => std::env::var("USER")
            .map_err(|_| Failure::Io("no user name", io::Error::other("pass --user NAME")))?,
    };
    let path = known_servers::default_path().map_err(Failure::Pins)?;
    let mut known = KnownServers::load(path).map_err(Failure::Pins)?;
    // Forgotten in memory only: the file keeps the old pin until a login verifies the new key.
    if options.forget_key && known.forget(&options.host, options.port) {
        println!(
            "Ignoring the key pinned for {} port {}; a successful login replaces it.",
            options.host, options.port
        );
    }
    let pinned_key = known.get(&options.host, options.port);

    let password = rpassword::prompt_password(format!("Password for {user} on {}: ", options.host))
        .map_err(|e| Failure::Io("could not read the password from the terminal", e))?;
    let config = Config {
        credentials: Credentials::new(user, Zeroizing::new(password)),
        session: options.session,
        pinned_key,
    };
    let mut connector = Connector::new(config, UnwrapErr(SysRng))?;
    let trace = Trace(options.verbose);

    let mut connection = connect(options, &trace)?;
    let mut progress = drive(&mut connection.stream, &mut connector, options, &trace)?;
    if progress == Progress::Reconnect {
        println!(
            "Someone else is at the Mac: logging in again on a new connection to ask for a \
             session of your own."
        );
        // The references close the first connection normally, not with a reset.
        connection.close_normally();
        drop(connection);
        connector = connector.reconnect()?;
        connection = connect(options, &trace)?;
        progress = drive(&mut connection.stream, &mut connector, options, &trace)?;
    }
    debug_assert_eq!(progress, Progress::Established);
    let key = connector.fingerprint().expect("known once logged in");
    let server_init = connector
        .server_init()
        .expect("known once logged in")
        .clone();
    let session = connector.finish()?;
    println!(
        "Prelude complete: ViewerInfo, SetMode(control), AutoPasteboard(start), \
         SetEncryption(1) and (2)."
    );
    match pinned_key {
        Some(_) => println!("The Mac's key matches the pinned key."),
        None => {
            known.set(&options.host, options.port, key);
            known.save().map_err(Failure::Pins)?;
            println!("Pinned the Mac's key {key} in {}.", known.path().display());
        }
    }
    Ok(LoggedIn {
        connection,
        session,
        server_init,
    })
}

fn connect(options: &LoginOptions, trace: &Trace) -> Result<Connection, Failure> {
    let addresses = (options.host.as_str(), options.port)
        .to_socket_addrs()
        .map_err(|e| Failure::Io("could not resolve the host", e))?;
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no address");
    for address in addresses {
        match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            Ok(stream) => {
                // Closing with a reset makes the Mac stop at once; a plain close leaves it
                // waiting. Set now, so that a process that is killed resets the connection too.
                stream
                    .set_nodelay(true)
                    .and_then(|()| stream.set_write_timeout(Some(READ_TIMEOUT)))
                    .and_then(|()| SockRef::from(&stream).set_linger(Some(Duration::ZERO)))
                    .map_err(|e| Failure::Io("could not set up the connection", e))?;
                println!("Connected to {} port {}.", options.host, options.port);
                trace.note(&format!("connected to {address}"));
                return Ok(Connection { stream });
            }
            Err(error) => last = error,
        }
    }
    Err(Failure::Io("could not connect", last))
}

pub struct Connection {
    pub stream: TcpStream,
}

impl Connection {
    fn close_normally(&mut self) {
        let _ = SockRef::from(&self.stream).set_linger(None);
    }
}

fn drive(
    stream: &mut TcpStream,
    connector: &mut Connector<Rng>,
    options: &LoginOptions,
    trace: &Trace,
) -> Result<Progress, Failure> {
    let mut buffer = vec![0u8; 64 * 1024];
    let mut progress = Progress::Continue;
    loop {
        while let Some(event) = connector.poll_event() {
            print_event(&event);
        }
        while let Some(output) = connector.poll_output() {
            trace.sent(output.label, &output.bytes, output.sensitive);
            stream
                .write_all(&output.bytes)
                .map_err(|e| Failure::Io("could not send", e))?;
        }
        if progress != Progress::Continue {
            return Ok(progress);
        }
        let phase = connector.phase();
        let timeout = if phase == Phase::SessionAnswer {
            if options.session == SessionChoice::ShareConsole {
                println!("Waiting for the person at the Mac to accept the request.");
            }
            ANSWER_TIMEOUT
        } else {
            READ_TIMEOUT
        };
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|e| Failure::Io("could not set a timeout", e))?;
        let read = match stream.read(&mut buffer) {
            Ok(0) => {
                trace.note("the Mac closed the connection");
                return Err(connector.closed().into());
            }
            Ok(read) => read,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return Err(Failure::Timeout(phase, timeout));
            }
            Err(e) => return Err(Failure::Io("could not receive", e)),
        };
        trace.received(&buffer[..read], phase);
        let result = connector.feed(&buffer[..read]);
        if result.is_err() {
            while let Some(event) = connector.poll_event() {
                print_event(&event);
            }
        }
        progress = result?;
    }
}

fn print_event(event: &Event) {
    match event {
        Event::SecurityTypes(types) => {
            println!("Protocol: RFB 003.889.");
            let names: Vec<String> = types.iter().map(|&t| security_type(t)).collect();
            println!("Security types offered: {}.", names.join(", "));
        }
        Event::ServerKey(key) => println!("The Mac's key: {key}."),
        Event::ServerVerified => {
            println!("The Mac proved that it knows the password (SRP M2 verified).");
        }
        Event::ServerInit(init) => print_server_init(init),
        Event::SessionPrompt(prompt) => print_prompt(prompt),
        Event::SessionRequested(SessionCommand::ShareConsole) => {
            println!("Asked to share the console.");
        }
        Event::SessionRequested(SessionCommand::OwnSession) => {
            println!("Asked for a session of your own.");
        }
        Event::SessionAccepted { word } => {
            println!("The Mac accepted the session request (word {word}).");
        }
        Event::MiscStatus(command) => match command {
            Some(command) => println!("MiscStatus {command} arrived before encryption."),
            None => println!("A MiscStatus without a command arrived before encryption."),
        },
        Event::Bell => println!("Bell arrived before encryption."),
        Event::EncryptionStarted { generation } => {
            println!("Encryption started (rekey generation {generation}).");
        }
        other => println!("{other:?}"),
    }
}

fn print_server_init(init: &ServerInit) {
    let format = init.pixel_format;
    println!(
        "ServerInit: {}×{}, {} bits per pixel, depth {}, name {:?}.",
        init.width, init.height, format.bits_per_pixel, format.depth, init.name
    );
    let flags = init.flags;
    let mut set = Vec::new();
    for (on, name) in [
        (flags.observe_only(), "observe only"),
        (flags.control_privilege(), "control privilege"),
        (flags.session_select_follows(), "session select follows"),
        (flags.capture_disabled(), "screen capture disabled"),
        (flags.extended(), "extended"),
    ] {
        if on {
            set.push(name.to_owned());
        }
    }
    set.push(format!(
        "at most {} virtual displays",
        flags.max_virtual_displays()
    ));
    println!("  flags {:#010x}: {}.", flags.0, set.join(", "));
    let accepted: Vec<String> = init.capabilities.accepted().map(client_message).collect();
    println!("  accepts the client messages {}.", accepted.join(", "));
}

fn print_prompt(prompt: &SessionPrompt) {
    match prompt.console_user() {
        Some(user) => println!("Session select: {user:?} is at the Mac."),
        None => println!("Session select: the prompt names no user at the Mac."),
    }
    let mut offered = Vec::new();
    if prompt.offers(SessionCommand::ShareConsole) {
        offered.push("share the console");
    }
    if prompt.offers(SessionCommand::OwnSession) {
        offered.push("a session of your own");
    }
    println!(
        "  flags {:#010x}: {}.",
        prompt.flags,
        if offered.is_empty() {
            "neither documented choice".to_owned()
        } else {
            offered.join(", ")
        }
    );
}

fn security_type(value: u8) -> String {
    let name = match value {
        2 => "VNC password",
        30 => "Apple Diffie-Hellman",
        31 => "ask to observe",
        32 => "ask to control",
        33 => "RSA and SRP",
        34 => "pre-shared key",
        35 => "Kerberos",
        36 => "SRP",
        _ => return value.to_string(),
    };
    format!("{value} ({name})")
}

fn client_message(value: u8) -> String {
    let name = match value {
        0x00 => "SetPixelFormat",
        0x02 => "SetEncodings",
        0x03 => "FramebufferUpdateRequest",
        0x04 => "KeyEvent",
        0x05 => "PointerEvent",
        0x06 => "ClientCutText",
        0x08 => "SetServerScaling",
        0x09 => "AutoFrameBufferUpdate",
        0x0a => "SetMode",
        0x0b => "pasteboard request",
        0x0d => "SetDisplay",
        0x10 => "click event",
        0x12 => "SetEncryption",
        0x15 => "AutoPasteboard",
        0x17 => "scroll and gesture",
        0x1a => "SetKeyboardInputSource",
        0x1c => "media stream",
        0x1d => "SetDisplayConfiguration",
        0x1f => "pasteboard",
        0x21 => "ViewerInfo",
        0x22 => "file copy",
        _ => return format!("{value:#04x}"),
    };
    format!("{value:#04x} {name}")
}

pub struct Trace(pub bool);

impl Trace {
    fn sent(&self, label: &str, bytes: &[u8], sensitive: bool) {
        if !self.0 {
            return;
        }
        if sensitive {
            eprintln!("→ {label}: {} bytes, credentials not shown", bytes.len());
        } else {
            eprintln!("→ {label}: {} bytes: {}", bytes.len(), hex(bytes));
        }
    }

    pub fn sent_record(&self, label: &str, len: usize) {
        if self.0 {
            eprintln!("→ {label} in a record: {len} bytes");
        }
    }

    pub fn received(&self, bytes: &[u8], phase: Phase) {
        if !self.0 {
            return;
        }
        if phase == Phase::Established {
            eprintln!("← {} bytes of records", bytes.len());
        } else {
            eprintln!("← {} bytes during {phase}: {}", bytes.len(), hex(bytes));
        }
    }

    pub fn note(&self, text: &str) {
        if self.0 {
            eprintln!("· {text}");
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    const SHOWN: usize = 96;
    let mut text: String = bytes
        .iter()
        .take(SHOWN)
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    if bytes.len() > SHOWN {
        text.push_str(&format!(" … ({} more)", bytes.len() - SHOWN));
    }
    text
}
