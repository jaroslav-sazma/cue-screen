use std::io::Write;
use std::net::{Shutdown, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use cue_rfb::client::{self as messages, Buttons, GesturePhase, ScrollWheel};
use cue_rfb::{
    Capabilities, DisplayChoice, InputCipher, MAX_BACKLOG_BYTES, Quality, ServerMessage,
    SessionWriter,
};

use crate::abi::{CueEnd, CueFrame, CueResult};
use crate::callbacks::Callbacks;
use crate::end::End;
use crate::frame::FrameShare;
use crate::lock;
use crate::session::{self, Setup};

static LIVE: AtomicUsize = AtomicUsize::new(0);

// How many clients still hold their threads or memory: for the tests that check nothing leaks.
#[doc(hidden)]
pub fn live_clients() -> usize {
    LIVE.load(Ordering::Acquire)
}

pub(crate) enum Command {
    Pause,
    Resume,
    Select(DisplayChoice),
    Quality(Quality),
    Refresh,
}

// What wakes the session thread: the reader's messages, the caller's commands, or a nudge to
// look at the flags.
pub(crate) enum Arrival {
    Message(ServerMessage, Instant),
    Closed,
    Failed(End),
    Command(Command),
    Wake,
}

// The sending half of the session, shared by the session thread and every caller of input:
// each message is sealed and written whole under the lock.
pub(crate) struct Writer {
    session: SessionWriter,
    stream: TcpStream,
    wire: Vec<u8>,
}

impl Writer {
    pub fn new(session: SessionWriter, stream: TcpStream) -> Self {
        Self {
            session,
            stream,
            wire: Vec::new(),
        }
    }

    pub fn send(&mut self, message: &[u8]) -> Result<(), End> {
        self.wire.clear();
        self.session.encrypt_message_into(message, &mut self.wire)?;
        self.stream
            .write_all(&self.wire)
            .map_err(|e| End::io(CueEnd::NETWORK, "could not send to the Mac", &e))
    }

    fn cipher(&self) -> &InputCipher {
        self.session.input_cipher()
    }
}

pub(crate) struct Shared {
    pub callbacks: Callbacks,
    pub frame: FrameShare,
    pub writer: Mutex<Option<Writer>>,
    pub capabilities: OnceLock<Capabilities>,
    pub queued_bytes: AtomicU64,
    pub overrun: AtomicBool,
    epoch: Instant,
    heard_us: AtomicU64,
    stopped: AtomicBool,
    failure: Mutex<Option<End>>,
    sockets: Mutex<Vec<TcpStream>>,
    sender: Sender<Arrival>,
    trust: Mutex<Option<bool>>,
    trusted: Condvar,
    watch_pasteboard: AtomicBool,
}

impl Shared {
    fn new(callbacks: Callbacks, sender: Sender<Arrival>, watch_pasteboard: bool) -> Self {
        LIVE.fetch_add(1, Ordering::AcqRel);
        Self {
            callbacks,
            frame: FrameShare::new(),
            writer: Mutex::new(None),
            capabilities: OnceLock::new(),
            queued_bytes: AtomicU64::new(0),
            overrun: AtomicBool::new(false),
            epoch: Instant::now(),
            heard_us: AtomicU64::new(0),
            stopped: AtomicBool::new(false),
            failure: Mutex::new(None),
            sockets: Mutex::new(Vec::new()),
            sender,
            trust: Mutex::new(None),
            trusted: Condvar::new(),
            watch_pasteboard: AtomicBool::new(watch_pasteboard),
        }
    }

    pub fn watches_pasteboard(&self) -> bool {
        self.watch_pasteboard.load(Ordering::Acquire)
    }

    // The request to watch the Mac's pasteboard, which the login and the stream driver send of
    // themselves, goes only while the caller wants it. The stream checks under the writer's lock,
    // so that it never overtakes the caller's own request to stop; what the login sent is set
    // right as the stream starts.
    pub fn holds_back(&self, message: &[u8]) -> bool {
        message == messages::auto_pasteboard(true) && !self.watches_pasteboard()
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub fn sender(&self) -> Sender<Arrival> {
        self.sender.clone()
    }

    // Ends every wait: the reads, a write blocked on a stalled connection, a deferred key, the
    // decoder's wait for the renderer, and the session thread's wait for messages. The Mac sees
    // the end of the stream at once and the reset as soon as the last descriptor closes, as
    // linger 0 asks.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        for socket in lock(&self.sockets).iter() {
            let _ = socket.shutdown(Shutdown::Both);
        }
        // Under the lock, so that a waiter between its check and its wait still hears it.
        drop(lock(&self.trust));
        self.trusted.notify_all();
        self.frame.close();
        let _ = self.sender.send(Arrival::Wake);
    }

    // A connection that `stop` must be able to interrupt; one it could not is not used.
    pub fn track(&self, stream: &TcpStream) -> Result<(), End> {
        let clone = stream
            .try_clone()
            .map_err(|e| End::io(CueEnd::NETWORK, "could not set up the connection", &e))?;
        lock(&self.sockets).push(clone);
        if self.stopped() {
            return Err(End::disconnected());
        }
        Ok(())
    }

    // The reset goes out once the last descriptor of the connection closes.
    pub fn release_connections(&self) {
        lock(&self.sockets).clear();
        lock(&self.writer).take();
    }

    pub fn fail(&self, end: End) {
        lock(&self.failure).get_or_insert(end);
        let _ = self.sender.send(Arrival::Wake);
    }

    pub fn failure(&self) -> Option<End> {
        lock(&self.failure).take()
    }

    pub fn heard(&self) {
        let micros = self.epoch.elapsed().as_micros() as u64;
        self.heard_us.store(micros, Ordering::Release);
    }

    pub fn last_heard(&self) -> Instant {
        self.epoch + Duration::from_micros(self.heard_us.load(Ordering::Acquire))
    }

    // Past the cap a session ends rather than hold more of the Mac's messages.
    pub fn queue(&self, len: usize) -> bool {
        let queued = self.queued_bytes.fetch_add(len as u64, Ordering::AcqRel) + len as u64;
        if queued > MAX_BACKLOG_BYTES {
            self.overrun.store(true, Ordering::Release);
            let _ = self.sender.send(Arrival::Wake);
            return false;
        }
        true
    }

    pub fn dequeue(&self, len: usize) -> u64 {
        self.queued_bytes.fetch_sub(len as u64, Ordering::AcqRel) - len as u64
    }

    // Before the question, so that no earlier answer counts for it.
    pub fn clear_trust(&self) {
        lock(&self.trust).take();
    }

    // The caller's verdict on a key, or None once stopped or after `limit`.
    pub fn wait_for_trust(&self, limit: Duration) -> Option<bool> {
        let deadline = Instant::now() + limit;
        let mut trust = lock(&self.trust);
        loop {
            if let Some(verdict) = trust.take() {
                return Some(verdict);
            }
            let now = Instant::now();
            if self.stopped() || now >= deadline {
                return None;
            }
            trust = self
                .trusted
                .wait_timeout(trust, deadline - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(crate) struct Client {
    shared: Arc<Shared>,
}

impl Client {
    pub fn start(setup: Setup, callbacks: Callbacks) -> Option<Self> {
        let (sender, receiver) = mpsc::channel();
        let shared = Arc::new(Shared::new(callbacks, sender, setup.watch_pasteboard));
        let thread_shared = Arc::clone(&shared);
        thread::Builder::new()
            .name("cue-session".into())
            .spawn(move || session::run(thread_shared, setup, receiver))
            .ok()?;
        Some(Self { shared })
    }

    pub fn command(&self, command: Command) -> u32 {
        if self.shared.stopped() || self.shared.sender.send(Arrival::Command(command)).is_err() {
            return CueResult::NOT_CONNECTED;
        }
        CueResult::OK
    }

    pub fn trust_key(&self, trust: bool) -> u32 {
        if self.shared.stopped() {
            return CueResult::NOT_CONNECTED;
        }
        *lock(&self.shared.trust) = Some(trust);
        self.shared.trusted.notify_all();
        CueResult::OK
    }

    // A panic in `body` ends the session, as one on the core's threads does: what it left half
    // done is not to be trusted.
    pub fn guarded(&self, body: impl FnOnce(&Self) -> u32) -> u32 {
        catch_unwind(AssertUnwindSafe(|| body(self))).unwrap_or_else(|_| {
            let _ = catch_unwind(AssertUnwindSafe(|| self.fail_unexpectedly()));
            CueResult::FAILED
        })
    }

    pub fn fail_unexpectedly(&self) {
        self.shared
            .fail(End::new(CueEnd::INTERNAL, "the core failed unexpectedly"));
    }

    pub fn disconnect(&self) {
        self.shared.stop();
    }

    // The gate closes first, so that the end the stop brings about is not reported.
    pub fn close(self) {
        self.shared.callbacks.close();
        self.shared.stop();
    }

    pub fn lock_frame(&self) -> Option<CueFrame> {
        self.shared.frame.lock()
    }

    pub fn unlock_frame(&self) {
        self.shared.frame.unlock();
    }

    // Kept for the rest of the session even when the message cannot go yet, during the login.
    pub fn watch_pasteboard(&self, watch: bool) -> u32 {
        self.shared.watch_pasteboard.store(watch, Ordering::Release);
        self.send(&messages::auto_pasteboard(watch))
    }

    pub fn key(&self, keysym: u32, down: bool) -> u32 {
        self.send(&messages::key_event(keysym, down))
    }

    pub fn pointer(&self, x: u16, y: u16, buttons: u8) -> u32 {
        self.send(&messages::pointer_event(Buttons(buttons), x, y))
    }

    pub fn click(&self, x: u16, y: u16, buttons: u8, clicks: u8) -> u32 {
        if clicks > 7 {
            return CueResult::INVALID_ARGUMENT;
        }
        let clicks = (clicks != 0).then_some(clicks);
        self.send_with_cipher(|cipher| {
            messages::click_event(cipher, Buttons(buttons), x, y, clicks).to_vec()
        })
    }

    pub fn scroll(&self, scroll: &ScrollWheel) -> u32 {
        self.send(&messages::scroll_wheel(scroll))
    }

    pub fn gesture_series(&self, begin: bool, series: u32, x: u16, y: u16) -> u32 {
        let message = if begin {
            messages::gesture_series_begin(series, x, y)
        } else {
            messages::gesture_series_end(series, x, y)
        };
        self.send(&message)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn gesture_scroll(
        &self,
        delta: [f32; 3],
        natural: bool,
        phase: GesturePhase,
        mask: u32,
        x: u16,
        y: u16,
    ) -> u32 {
        if !delta.iter().all(|v| v.is_finite()) {
            return CueResult::INVALID_ARGUMENT;
        }
        let [dx, dy, dz] = delta;
        self.send(&messages::gesture_scroll(
            dx, dy, dz, natural, phase, mask, x, y,
        ))
    }

    pub fn send(&self, message: &[u8]) -> u32 {
        self.send_with_cipher(|_| message.to_vec())
    }

    // Builds the message with the record layer's input cipher, which a click needs, and sends
    // it at once from the calling thread.
    pub fn send_with_cipher(&self, build: impl FnOnce(&InputCipher) -> Vec<u8>) -> u32 {
        if self.shared.stopped() {
            return CueResult::NOT_CONNECTED;
        }
        let mut writer = lock(&self.shared.writer);
        let Some(writer) = writer.as_mut() else {
            return CueResult::NOT_CONNECTED;
        };
        let message = zeroize::Zeroizing::new(build(writer.cipher()));
        let accepted = self
            .shared
            .capabilities
            .get()
            .is_some_and(|capabilities| capabilities.accepts(message[0]));
        if !accepted {
            return CueResult::UNSUPPORTED;
        }
        match writer.send(&message) {
            Ok(()) => CueResult::OK,
            // The write the disconnect interrupted.
            Err(_) if self.shared.stopped() => CueResult::NOT_CONNECTED,
            Err(end) => {
                self.shared.fail(end);
                CueResult::FAILED
            }
        }
    }
}
