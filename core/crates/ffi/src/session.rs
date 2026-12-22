use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use cue_rfb::client as messages;
use cue_rfb::{
    Backlog, Config, Connector, Credentials, CursorUpdate, Decoder, DisplayChoice, Event,
    Fingerprint, Framebuffer, Layout, MessageSplitter, MiscStatus, Pacer, Phase, Progress, Quality,
    ServerEvent, ServerInit, ServerMessage, Session, SessionChoice, SessionCommand, SessionReader,
    StreamConfig, StreamDriver,
};
use getrandom::SysRng;
use rand_core::UnwrapErr;
use zeroize::{Zeroize, Zeroizing};

use crate::abi::{CueEnd, CueKeyVerdict, CueQuality, CueState};
use crate::client::{Arrival, Command, Shared, Writer};
use crate::end::End;
use crate::{lock, net};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(15);
// The Mac answers a session request once its user accepts it or the new session is up.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const TRUST_TIMEOUT: Duration = Duration::from_secs(300);
const LAYOUT_WAIT: Duration = Duration::from_secs(5);
// The Mac sends its heartbeat after 2 s without anything else to send. A Mac silent that long is
// reported, and one silent for GIVE_UP more is given up on: the keepalive catches a Mac that is
// gone, this one whose system still answers while its Screen Sharing does not.
const SILENCE: Duration = Duration::from_secs(8);
const GIVE_UP: Duration = Duration::from_secs(20);

type Rng = UnwrapErr<SysRng>;

pub(crate) struct Setup {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: Zeroizing<String>,
    pub session: SessionChoice,
    pub quality: Quality,
    pub display: DisplayChoice,
    pub pinned: Option<Fingerprint>,
    pub watch_pasteboard: bool,
}

// The session thread: it connects and logs in, then decodes what the reader thread hands it,
// and it alone calls back. `ended` is its last word.
pub(crate) fn run(shared: Arc<Shared>, setup: Setup, receiver: Receiver<Arrival>) {
    shared.callbacks.bind_to_current_thread();
    net::raise_thread_priority();
    let end = catch_unwind(AssertUnwindSafe(|| session(&shared, setup, &receiver)))
        .unwrap_or_else(|_| End::new(CueEnd::INTERNAL, "the core failed unexpectedly"));
    shared.stop();
    shared.release_connections();
    drop(receiver);
    shared.callbacks.ended(&end);
}

fn session(shared: &Arc<Shared>, setup: Setup, receiver: &Receiver<Arrival>) -> End {
    let Setup {
        host,
        port,
        user,
        password,
        session,
        quality,
        display,
        pinned,
        watch_pasteboard: _,
    } = setup;
    let config = Config {
        credentials: Credentials::new(user, password),
        session,
        pinned_key: pinned,
    };
    match log_in(shared, &host, port, config) {
        Ok(logged_in) => stream(shared, logged_in, quality, display, receiver),
        Err(end) => end,
    }
}

// What ended a wait that a disconnect interrupts is the disconnect.
fn interrupted(shared: &Shared, end: End) -> End {
    if shared.stopped() {
        End::disconnected()
    } else {
        end
    }
}

struct LoggedIn {
    stream: TcpStream,
    session: Session,
    init: ServerInit,
    key: Fingerprint,
    // Whether the login asked the Mac to watch its pasteboard.
    watching: bool,
}

fn log_in(shared: &Shared, host: &str, port: u16, config: Config) -> Result<LoggedIn, End> {
    let ask = config.pinned_key.is_none();
    let mut connector = Connector::new(config, UnwrapErr(SysRng))?;
    shared.callbacks.state(CueState::CONNECTING);
    let mut stream = connect(shared, host, port)?;
    shared.callbacks.state(CueState::LOGGING_IN);
    let mut watching = false;
    let mut progress = drive(shared, &mut stream, &mut connector, ask, &mut watching)?;
    if progress == Progress::Reconnect {
        // Someone else is at the Mac: Apple's viewer logs in again on a new connection before
        // it sends the credentials of a session of its own, and closes the first one normally.
        shared.callbacks.state(CueState::RECONNECTING);
        net::close_normally(&stream);
        drop(stream);
        shared.release_connections();
        connector = connector.reconnect()?;
        stream = connect(shared, host, port)?;
        watching = false;
        progress = drive(shared, &mut stream, &mut connector, false, &mut watching)?;
    }
    if progress != Progress::Established {
        return Err(End::new(
            CueEnd::PROTOCOL,
            "the Mac asked for a reconnection twice",
        ));
    }
    let (Some(key), Some(init)) = (connector.fingerprint(), connector.server_init().cloned())
    else {
        return Err(End::new(
            CueEnd::INTERNAL,
            "the login ended without the Mac's key",
        ));
    };
    let session = connector.finish()?;
    Ok(LoggedIn {
        stream,
        session,
        init,
        key,
        watching,
    })
}

fn connect(shared: &Shared, host: &str, port: u16) -> Result<TcpStream, End> {
    let addresses = (host, port).to_socket_addrs().map_err(|e| {
        interrupted(
            shared,
            End::io(CueEnd::NOT_FOUND, "could not find the Mac", &e),
        )
    })?;
    let mut last = None;
    for address in addresses {
        if shared.stopped() {
            return Err(End::disconnected());
        }
        match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            Ok(stream) => {
                net::configure(&stream, WRITE_TIMEOUT)
                    .map_err(|e| End::io(CueEnd::NETWORK, "could not set up the connection", &e))?;
                shared.track(&stream)?;
                return Ok(stream);
            }
            Err(error) => last = Some(error),
        }
    }
    let end = match last {
        Some(error) => End::io(CueEnd::UNREACHABLE, "could not connect to the Mac", &error),
        None => End::new(CueEnd::NOT_FOUND, "the Mac's name has no address"),
    };
    Err(interrupted(shared, end))
}

fn drive(
    shared: &Shared,
    stream: &mut TcpStream,
    connector: &mut Connector<Rng>,
    ask: bool,
    watching: &mut bool,
) -> Result<Progress, End> {
    let mut buffer = vec![0u8; 64 << 10];
    let mut progress = Progress::Continue;
    loop {
        // Events first: the user name, sealed to the Mac's key, waits in the output until the
        // key is trusted.
        while let Some(event) = connector.poll_event() {
            match event {
                Event::ServerKey(key) if ask => trust(shared, &key)?,
                Event::SessionRequested(SessionCommand::ShareConsole) => {
                    shared.callbacks.state(CueState::AWAITING_APPROVAL);
                }
                _ => {}
            }
        }
        while let Some(output) = connector.poll_output() {
            if output.bytes == messages::auto_pasteboard(true) {
                if shared.holds_back(&output.bytes) {
                    continue;
                }
                *watching = true;
            }
            stream.write_all(&output.bytes).map_err(|e| {
                interrupted(
                    shared,
                    End::io(CueEnd::NETWORK, "could not send to the Mac", &e),
                )
            })?;
        }
        if progress != Progress::Continue {
            return Ok(progress);
        }
        let phase = connector.phase();
        let timeout = if phase == Phase::SessionAnswer {
            ANSWER_TIMEOUT
        } else {
            READ_TIMEOUT
        };
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|e| End::io(CueEnd::NETWORK, "could not set a timeout", &e))?;
        let read = match stream.read(&mut buffer) {
            Ok(0) => return Err(interrupted(shared, connector.closed().into())),
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                let message = format!(
                    "the Mac did not answer within {} s during {phase}",
                    timeout.as_secs()
                );
                return Err(interrupted(shared, End::new(CueEnd::TIMED_OUT, message)));
            }
            Err(e) => {
                return Err(interrupted(
                    shared,
                    End::io(CueEnd::NETWORK, "could not receive from the Mac", &e),
                ));
            }
        };
        if shared.stopped() {
            return Err(End::disconnected());
        }
        progress = connector.feed(&buffer[..read])?;
    }
}

fn trust(shared: &Shared, key: &Fingerprint) -> Result<(), End> {
    let rejected = || End::new(CueEnd::KEY_REJECTED, "the Mac's key was not trusted");
    shared.clear_trust();
    match shared.callbacks.server_key(key) {
        Some(CueKeyVerdict::ACCEPT) => Ok(()),
        Some(CueKeyVerdict::DEFER) => match shared.wait_for_trust(TRUST_TIMEOUT) {
            Some(true) => Ok(()),
            Some(false) => Err(rejected()),
            None if shared.stopped() => Err(End::disconnected()),
            None => Err(End::new(
                CueEnd::KEY_REJECTED,
                "no one decided whether to trust the Mac's key",
            )),
        },
        _ => Err(rejected()),
    }
}

fn stream(
    shared: &Arc<Shared>,
    logged_in: LoggedIn,
    quality: Quality,
    display: DisplayChoice,
    receiver: &Receiver<Arrival>,
) -> End {
    let LoggedIn {
        stream,
        session,
        init,
        key,
        watching,
    } = logged_in;
    let _ = shared.capabilities.set(init.capabilities);
    let read_stream = match stream
        .try_clone()
        .and_then(|clone| clone.set_read_timeout(None).map(|()| clone))
    {
        Ok(clone) => clone,
        Err(e) => return End::io(CueEnd::NETWORK, "could not share the connection", &e),
    };
    let framebuffer = match Framebuffer::new(init.width, init.height) {
        Ok(framebuffer) => framebuffer,
        Err(error) => return error.into(),
    };
    let (reader, writer) = session.split();
    *lock(&shared.writer) = Some(Writer::new(writer, stream));
    shared.heard();
    shared.callbacks.session(&init, &key);
    shared.callbacks.state(CueState::STREAMING);
    let reader_thread = {
        let shared = Arc::clone(shared);
        thread::Builder::new()
            .name("cue-reader".into())
            .spawn(move || {
                let read = catch_unwind(AssertUnwindSafe(|| read(&shared, read_stream, reader)));
                if read.is_err() {
                    shared.fail(End::new(CueEnd::INTERNAL, "the core failed unexpectedly"));
                }
            })
    };
    let reader_thread = match reader_thread {
        Ok(handle) => handle,
        Err(e) => return End::io(CueEnd::INTERNAL, "could not start the reader", &e),
    };
    let end = Streaming::new(shared, &init, quality, display, framebuffer).run(receiver, watching);
    shared.stop();
    let _ = reader_thread.join();
    end
}

// The reader thread: receive, decrypt and split, never decode, so that the Mac never waits to
// write; it reads no input while it writes an update. The login may have decrypted the Mac's
// first messages already, so they are split before the first read.
fn read(shared: &Shared, mut stream: TcpStream, mut reader: SessionReader) {
    net::raise_thread_priority();
    let sender = shared.sender();
    let mut splitter = MessageSplitter::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut at = Instant::now();
    let outcome = 'reading: loop {
        loop {
            match splitter.next_from(&mut reader) {
                Ok(Some(message)) => {
                    if !shared.queue(message.len())
                        || sender.send(Arrival::Message(message, at)).is_err()
                    {
                        return;
                    }
                }
                Ok(None) => break,
                Err(error) => break 'reading Arrival::Failed(error.into()),
            }
        }
        let read = match stream.read(&mut buffer) {
            Ok(0) => break Arrival::Closed,
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            // A Mac that ends a session resets the connection as often as it closes it.
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => break Arrival::Closed,
            // The keepalive's probes went unanswered.
            Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                break Arrival::Failed(End::io(
                    CueEnd::TIMED_OUT,
                    "the connection to the Mac timed out",
                    &e,
                ));
            }
            Err(e) => {
                break Arrival::Failed(End::io(
                    CueEnd::NETWORK,
                    "could not receive from the Mac",
                    &e,
                ));
            }
        };
        at = Instant::now();
        shared.heard();
        if let Err(error) = reader.decrypt(&buffer[..read]) {
            break Arrival::Failed(error.into());
        }
    };
    if !shared.stopped() {
        let _ = sender.send(outcome);
    }
}

struct Streaming<'a> {
    shared: &'a Shared,
    driver: StreamDriver,
    decoder: Decoder,
    framebuffer: Framebuffer,
    pacer: Pacer,
    server_init: (u16, u16),
    waiting_since: Option<Instant>,
    heartbeat_seen: bool,
    responding: bool,
    layout: Option<Layout>,
    mac_ended: bool,
}

fn quality_code(quality: Quality) -> u32 {
    match quality {
        Quality::Full => CueQuality::FULL,
        Quality::Adaptive => CueQuality::ADAPTIVE,
    }
}

impl<'a> Streaming<'a> {
    fn new(
        shared: &'a Shared,
        init: &ServerInit,
        quality: Quality,
        display: DisplayChoice,
        framebuffer: Framebuffer,
    ) -> Self {
        Self {
            shared,
            driver: StreamDriver::new(StreamConfig { quality, display }),
            decoder: Decoder::new(),
            framebuffer,
            pacer: Pacer::new(),
            server_init: (init.width, init.height),
            waiting_since: None,
            heartbeat_seen: false,
            responding: true,
            layout: None,
            mac_ended: false,
        }
    }

    fn run(&mut self, receiver: &Receiver<Arrival>, watching: bool) -> End {
        self.shared
            .callbacks
            .quality(quality_code(self.driver.quality()));
        if let Err(end) = self.settle_pasteboard_watch(watching) {
            return end;
        }
        loop {
            self.give_up_waiting();
            if let Some(end) = self.watch() {
                return end;
            }
            if let Err(end) = self.flush() {
                return end;
            }
            if self.shared.stopped() {
                return End::disconnected();
            }
            if let Some(end) = self.shared.failure() {
                return end;
            }
            if self.shared.overrun.load(Ordering::Acquire) {
                return End::new(
                    CueEnd::BACKLOG,
                    "decoding fell more than 2 GiB behind the Mac",
                );
            }
            let arrival = match self.deadline() {
                Some(deadline) => {
                    receiver.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                }
                None => receiver.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match arrival {
                Ok(Arrival::Message(message, at)) => {
                    let queued = self.shared.dequeue(message.len());
                    if let Err(error) = self.decode(&message, at, queued) {
                        return interrupted(self.shared, error.into());
                    }
                }
                Ok(Arrival::Command(command)) => self.command(command),
                Ok(Arrival::Wake) | Err(RecvTimeoutError::Timeout) => {}
                Ok(Arrival::Closed) if self.mac_ended => {
                    return End::new(CueEnd::SESSION_ENDED, "the Mac's user ended the session");
                }
                Ok(Arrival::Closed) => {
                    return End::new(CueEnd::CLOSED, "the Mac closed the connection");
                }
                Ok(Arrival::Failed(end)) => return interrupted(self.shared, end),
                Err(RecvTimeoutError::Disconnected) => {
                    return End::new(CueEnd::INTERNAL, "the session lost its messages");
                }
            }
        }
    }

    fn deadline(&self) -> Option<Instant> {
        let silence = self.heartbeat_seen.then(|| {
            let wait = if self.responding {
                SILENCE
            } else {
                SILENCE + GIVE_UP
            };
            self.shared.last_heard() + wait
        });
        let layout = self.waiting_since.map(|since| since + LAYOUT_WAIT);
        silence.into_iter().chain(layout).min()
    }

    fn decode(
        &mut self,
        message: &ServerMessage,
        at: Instant,
        queued: u64,
    ) -> Result<(), cue_rfb::Error> {
        let started = Instant::now();
        self.decoder.apply(message, &mut self.framebuffer)?;
        let pacing = self.pacer.observe(
            Backlog {
                wait: started.saturating_duration_since(at),
                bytes: queued,
            },
            started,
        );
        self.driver.set_pacing(pacing);
        while let Some(event) = self.decoder.poll_event() {
            self.driver.handle(&event);
            self.event(event);
        }
        Ok(())
    }

    fn event(&mut self, event: ServerEvent) {
        let callbacks = &self.shared.callbacks;
        match event {
            ServerEvent::UpdateEnd => self.update_ended(),
            ServerEvent::Layout(layout) => self.layout = Some(layout),
            ServerEvent::Cursor(CursorUpdate::Shape(shape)) => callbacks.cursor(&shape),
            ServerEvent::CursorPosition { x, y } => callbacks.cursor_position(x, y),
            ServerEvent::MiscStatus(MiscStatus::Heartbeat) => self.heartbeat_seen = true,
            ServerEvent::MiscStatus(status) => {
                self.mac_ended |= status == MiscStatus::SessionEnded;
                callbacks.status(status.code());
            }
            ServerEvent::KeyboardSource(source) => callbacks.keyboard(&source),
            ServerEvent::Pasteboard(reply) => {
                if let Ok(mut items) = reply.items() {
                    callbacks.pasteboard(reply.tag, reply.promises, &items);
                    for flavor in items.iter_mut().flat_map(|item| item.flavors.iter_mut()) {
                        flavor.data.zeroize();
                    }
                }
            }
            ServerEvent::Bell => callbacks.bell(),
            _ => {}
        }
    }

    // A whole update is in: the renderer gets it, and the layout it carried, at once.
    fn update_ended(&mut self) {
        let callbacks = &self.shared.callbacks;
        let ready = self.shared.frame.publish(&mut self.framebuffer);
        if let Some(layout) = self.layout.take() {
            callbacks.layout(&layout);
        }
        if ready {
            callbacks.frame_ready();
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Pause => self.driver.pause(),
            Command::Resume => self.driver.resume(),
            Command::Select(choice) => self.driver.select_display(choice),
            Command::Refresh => self.driver.refresh(),
            Command::Quality(quality) => {
                self.driver.set_quality(quality);
                self.shared.callbacks.quality(quality_code(quality));
            }
        }
    }

    // A Mac that sends no layout, or none that names the selected display, is armed over what
    // it sends after a while; each display selection starts the wait again.
    fn give_up_waiting(&mut self) {
        if !self.driver.awaiting_layout() {
            self.waiting_since = None;
            return;
        }
        let since = *self.waiting_since.get_or_insert_with(Instant::now);
        if since.elapsed() >= LAYOUT_WAIT {
            self.driver
                .arm_without_layout(self.server_init.0, self.server_init.1);
            self.waiting_since = None;
        }
    }

    // Silence counts only once the Mac has shown that it sends a heartbeat.
    fn watch(&mut self) -> Option<End> {
        if !self.heartbeat_seen {
            return None;
        }
        let quiet = self.shared.last_heard().elapsed();
        let silence = Silence::after(quiet);
        if silence == Silence::GivenUp {
            let message = format!("the Mac sent nothing for {} s", quiet.as_secs());
            return Some(End::new(CueEnd::TIMED_OUT, message));
        }
        let silent = silence == Silence::NotResponding;
        if silent == self.responding {
            self.responding = !silent;
            let state = if silent {
                CueState::NOT_RESPONDING
            } else {
                CueState::STREAMING
            };
            self.shared.callbacks.state(state);
        }
        None
    }

    // The caller may have changed its mind while the login could not yet send its word.
    fn settle_pasteboard_watch(&self, watching: bool) -> Result<(), End> {
        let mut writer = lock(&self.shared.writer);
        let Some(writer) = writer.as_mut() else {
            return Err(End::disconnected());
        };
        let wanted = self.shared.watches_pasteboard();
        if wanted == watching {
            return Ok(());
        }
        writer
            .send(&messages::auto_pasteboard(wanted))
            .map_err(|end| interrupted(self.shared, end))
    }

    fn flush(&mut self) -> Result<(), End> {
        let Some(first) = self.driver.poll_message() else {
            return Ok(());
        };
        let mut writer = lock(&self.shared.writer);
        let Some(writer) = writer.as_mut() else {
            return Err(End::disconnected());
        };
        let mut next = Some(first);
        while let Some(message) = next {
            if message.label.starts_with("SetDisplay") {
                self.waiting_since = Some(Instant::now());
            }
            if self.shared.holds_back(&message.bytes) {
                next = self.driver.poll_message();
                continue;
            }
            writer
                .send(&message.bytes)
                .map_err(|end| interrupted(self.shared, end))?;
            next = self.driver.poll_message();
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Silence {
    Responding,
    NotResponding,
    GivenUp,
}

impl Silence {
    fn after(quiet: Duration) -> Self {
        if quiet >= SILENCE + GIVE_UP {
            Self::GivenUp
        } else if quiet >= SILENCE {
            Self::NotResponding
        } else {
            Self::Responding
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_mac_is_reported_after_8_s_and_given_up_on_20_s_later() {
        let s = Duration::from_secs;
        assert_eq!(Silence::after(s(0)), Silence::Responding);
        assert_eq!(
            Silence::after(s(8) - Duration::from_millis(1)),
            Silence::Responding
        );
        assert_eq!(Silence::after(s(8)), Silence::NotResponding);
        assert_eq!(Silence::after(s(27)), Silence::NotResponding);
        assert_eq!(Silence::after(s(28)), Silence::GivenUp);
    }
}
