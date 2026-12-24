// The C interface end to end, against a Mac played by the test on loopback: the login, the
// picture through the frame lock, the callbacks, the input the Mac receives, and the end of a
// session in every way it can end, with nothing left running. Every unsafe block here rests on
// the header's contract: what the core passes a callback is valid for the call, and what the test
// passes the core outlives the call.
#![allow(unsafe_code, clippy::undocumented_unsafe_blocks)]

#[path = "../../rfb/tests/support/mod.rs"]
mod support;

use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::ptr;
use std::sync::atomic::{AtomicPtr, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use cue_ffi::*;
use cue_rfb::client::{
    self, Buttons, GesturePhase, MomentumPhase, PUSH_PAUSED, SET_PIXEL_FORMAT_BGRX, ScrollWheel,
    auto_framebuffer_update, framebuffer_update_request,
};
use cue_rfb::pasteboard::{self, Item};
use cue_rfb::{Encodings, Fingerprint, Quality, Rect};
use flate2::{Compress, Compression, FlushCompress};
use support::{FakeMac, MacRecords, USER, live_acknowledgement, prompt, server_init, vector};

const WAIT: Duration = Duration::from_secs(10);

// One session at a time, so that the count of live clients belongs to the running test.
fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, PartialEq)]
enum Seen {
    State(u32),
    Key([u8; 32]),
    Session {
        name: String,
        key: [u8; 32],
        width: u16,
        height: u16,
    },
    Layout {
        size: (u32, u32),
        current: u32,
        displays: Vec<(u32, CueRect, CueRect, f64)>,
    },
    FrameReady,
    Cursor {
        id: u32,
        size: (u32, u32),
        hotspot: (u32, u32),
        scale: f64,
        bgra: Vec<u8>,
    },
    CursorPosition(u16, u16),
    Status(u32),
    Keyboard(String, bool),
    Pasteboard {
        tag: u32,
        items: Vec<Vec<(String, Vec<u8>)>>,
    },
    Bell,
    Quality(u32),
    Ended(u32, String),
}

// The context the callbacks get: what they saw goes to the test, and the answer to a key comes
// from it.
struct Recorder {
    sender: Mutex<Sender<Seen>>,
    verdict: AtomicU32,
    free_on_end: AtomicPtr<CueClient>,
}

fn recorder(cx: *mut c_void) -> &'static Recorder {
    // SAFETY: every test passes a Recorder that outlives its client.
    unsafe { &*cx.cast::<Recorder>() }
}

fn see(cx: *mut c_void, seen: Seen) {
    let _ = recorder(cx).sender.lock().unwrap().send(seen);
}

unsafe fn bytes<'a>(bytes: CueBytes) -> &'a [u8] {
    if bytes.len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(bytes.data, bytes.len) }
    }
}

unsafe extern "C" fn on_state(cx: *mut c_void, state: u32) {
    see(cx, Seen::State(state));
}

unsafe extern "C" fn on_key(cx: *mut c_void, key: *const u8) -> u32 {
    let key: [u8; 32] = unsafe { std::slice::from_raw_parts(key, 32) }
        .try_into()
        .unwrap();
    see(cx, Seen::Key(key));
    recorder(cx).verdict.load(Ordering::SeqCst)
}

unsafe extern "C" fn on_session(cx: *mut c_void, info: *const CueSessionInfo) {
    let info = unsafe { &*info };
    let name = String::from_utf8(unsafe { bytes(info.name) }.to_vec()).unwrap();
    let key = unsafe { std::slice::from_raw_parts(info.key, 32) }
        .try_into()
        .unwrap();
    see(
        cx,
        Seen::Session {
            name,
            key,
            width: info.width,
            height: info.height,
        },
    );
}

unsafe extern "C" fn on_layout(cx: *mut c_void, layout: *const CueLayout) {
    let layout = unsafe { &*layout };
    let displays = unsafe { std::slice::from_raw_parts(layout.displays, layout.display_count) }
        .iter()
        .map(|d| (d.id, d.points, d.framebuffer, d.density))
        .collect();
    see(
        cx,
        Seen::Layout {
            size: (layout.framebuffer_width, layout.framebuffer_height),
            current: layout.current,
            displays,
        },
    );
}

unsafe extern "C" fn on_frame_ready(cx: *mut c_void) {
    see(cx, Seen::FrameReady);
}

unsafe extern "C" fn on_cursor(cx: *mut c_void, cursor: *const CueCursor) {
    let cursor = unsafe { &*cursor };
    let len = (cursor.width * cursor.height * 4) as usize;
    see(
        cx,
        Seen::Cursor {
            id: cursor.id,
            size: (cursor.width, cursor.height),
            hotspot: (cursor.hotspot_x, cursor.hotspot_y),
            scale: cursor.scale,
            bgra: unsafe { std::slice::from_raw_parts(cursor.bgra, len) }.to_vec(),
        },
    );
}

unsafe extern "C" fn on_cursor_position(cx: *mut c_void, x: u16, y: u16) {
    see(cx, Seen::CursorPosition(x, y));
}

unsafe extern "C" fn on_status(cx: *mut c_void, status: u32) {
    see(cx, Seen::Status(status));
}

unsafe extern "C" fn on_keyboard(cx: *mut c_void, source: CueBytes, secure: bool) {
    let source = String::from_utf8(unsafe { bytes(source) }.to_vec()).unwrap();
    see(cx, Seen::Keyboard(source, secure));
}

unsafe extern "C" fn on_pasteboard(cx: *mut c_void, pasteboard: *const CuePasteboard) {
    let pasteboard = unsafe { &*pasteboard };
    let items = unsafe { std::slice::from_raw_parts(pasteboard.items, pasteboard.item_count) };
    let items = items
        .iter()
        .map(|item| {
            unsafe { std::slice::from_raw_parts(item.flavors, item.flavor_count) }
                .iter()
                .map(|f| unsafe {
                    (
                        String::from_utf8(bytes(f.name).to_vec()).unwrap(),
                        bytes(f.data).to_vec(),
                    )
                })
                .collect()
        })
        .collect();
    see(
        cx,
        Seen::Pasteboard {
            tag: pasteboard.tag,
            items,
        },
    );
}

unsafe extern "C" fn on_bell(cx: *mut c_void) {
    see(cx, Seen::Bell);
}

unsafe extern "C" fn on_quality(cx: *mut c_void, quality: u32) {
    see(cx, Seen::Quality(quality));
}

unsafe extern "C" fn on_ended(cx: *mut c_void, code: u32, message: CueBytes) {
    let message = String::from_utf8(unsafe { bytes(message) }.to_vec()).unwrap();
    see(cx, Seen::Ended(code, message));
    let client = recorder(cx)
        .free_on_end
        .swap(ptr::null_mut(), Ordering::SeqCst);
    if !client.is_null() {
        unsafe { cue_client_free(client) };
    }
}

fn callbacks() -> CueCallbacks {
    CueCallbacks {
        state: Some(on_state),
        server_key: Some(on_key),
        session: Some(on_session),
        layout: Some(on_layout),
        frame_ready: Some(on_frame_ready),
        cursor: Some(on_cursor),
        cursor_position: Some(on_cursor_position),
        status: Some(on_status),
        keyboard: Some(on_keyboard),
        pasteboard: Some(on_pasteboard),
        bell: Some(on_bell),
        quality: Some(on_quality),
        ended: Some(on_ended),
    }
}

struct Options {
    session: u32,
    quality: u32,
    display: u32,
    pinned: Option<[u8; 32]>,
    verdict: u32,
    watch_pasteboard: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            session: CueSession::OWN,
            quality: CueQuality::FULL,
            display: CueDisplaySelection::UNCHANGED,
            pinned: None,
            verdict: CueKeyVerdict::ACCEPT,
            watch_pasteboard: true,
        }
    }
}

// The test's side of one client: its handle, the recorder its callbacks fill, and what they
// saw.
struct Client {
    handle: *mut CueClient,
    recorder: Box<Recorder>,
    seen: Receiver<Seen>,
    log: Vec<Seen>,
    pending: Vec<Seen>,
}

impl Client {
    fn connect(port: u16, options: Options) -> Self {
        let (sender, seen) = mpsc::channel();
        let recorder = Box::new(Recorder {
            sender: Mutex::new(sender),
            verdict: AtomicU32::new(options.verdict),
            free_on_end: AtomicPtr::new(ptr::null_mut()),
        });
        let password = vector("srp_password");
        let config = CueConfig {
            host: CueBytes::of(b"127.0.0.1"),
            user: CueBytes::of(USER.as_bytes()),
            password: CueBytes::of(&password),
            pinned_key: options
                .pinned
                .as_ref()
                .map_or(ptr::null(), |key| key.as_ptr()),
            port,
            session: options.session,
            quality: options.quality,
            display: options.display,
            display_id: 0,
            watch_pasteboard: options.watch_pasteboard,
        };
        let context = ptr::from_ref::<Recorder>(&recorder).cast_mut().cast();
        let handle = unsafe { cue_client_new(&config, &callbacks(), context) };
        assert!(!handle.is_null());
        Self {
            handle,
            recorder,
            seen,
            log: Vec::new(),
            pending: Vec::new(),
        }
    }

    // The first callback that `wanted` picks and no earlier wait took; the others wait for a
    // later one, and the log keeps them all.
    fn wait_for(&mut self, what: &str, wanted: impl Fn(&Seen) -> bool) -> Seen {
        self.wait_within(WAIT, what, wanted)
    }

    fn wait_within(&mut self, limit: Duration, what: &str, wanted: impl Fn(&Seen) -> bool) -> Seen {
        if let Some(at) = self.pending.iter().position(&wanted) {
            return self.pending.remove(at);
        }
        let deadline = Instant::now() + limit;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.seen.recv_timeout(left) {
                Ok(seen) => {
                    self.log.push(seen.clone());
                    if wanted(&seen) {
                        return seen;
                    }
                    self.pending.push(seen);
                }
                Err(_) => panic!("no {what} within {limit:?}; saw {:?}", self.log),
            }
        }
    }

    fn ended(&mut self) -> (u32, String) {
        match self.wait_for("end", |s| matches!(s, Seen::Ended(..))) {
            Seen::Ended(code, message) => (code, message),
            _ => unreachable!(),
        }
    }

    fn quiet_for(&mut self, time: Duration, unwanted: impl Fn(&Seen) -> bool) {
        let deadline = Instant::now() + time;
        while let Ok(seen) = self
            .seen
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            assert!(!unwanted(&seen), "unexpected {seen:?}");
            self.log.push(seen);
        }
    }

    fn states(&self) -> Vec<u32> {
        self.log
            .iter()
            .filter_map(|s| match s {
                Seen::State(state) => Some(*state),
                _ => None,
            })
            .collect()
    }

    fn free(mut self) {
        unsafe { cue_client_free(self.handle) };
        self.handle = ptr::null_mut();
        assert_no_client_left();
    }
}

// A test that fails still frees its client before the recorder the callbacks use goes away.
impl Drop for Client {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { cue_client_free(self.handle) };
        }
    }
}

fn assert_no_client_left() {
    let deadline = Instant::now() + WAIT;
    while live_clients() != 0 {
        assert!(Instant::now() < deadline, "a client is still running");
        thread::sleep(Duration::from_millis(10));
    }
}

fn listen() -> (TcpListener, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

// The Mac's side of one connection.
struct Mac {
    stream: TcpStream,
    fake: FakeMac,
    out: MacRecords,
    inbound: MacRecords,
    plain: Vec<u8>,
    zlib: Compress,
}

impl Mac {
    fn accept(listener: &TcpListener) -> Self {
        let (stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        Self {
            stream,
            fake: FakeMac::new(),
            out: MacRecords::new(),
            inbound: MacRecords::new(),
            plain: Vec::new(),
            zlib: Compress::new(Compression::new(1), true),
        }
    }

    fn read(&mut self, len: usize) -> Vec<u8> {
        let mut out = vec![0; len];
        self.stream.read_exact(&mut out).unwrap();
        out
    }

    fn write(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).unwrap();
    }

    // Up to the key the Mac presents.
    fn offer_key(&mut self) {
        self.write(b"RFB 003.889\n");
        assert_eq!(self.read(12), b"RFB 003.889\n");
        self.write(&[2, 33, 36]);
        assert_eq!(self.read(15)[0], 33);
        let answer = self.fake.key_answer();
        self.write(&answer);
    }

    // The rest of the login, up to ClientInit.
    fn prove(&mut self) {
        let identity = self.read(654);
        assert_eq!(self.fake.identity(&identity), USER);
        let challenge = self.fake.challenge();
        self.write(&challenge);
        let mut proof = self.read(4);
        let len = support::be32(&proof) as usize;
        proof.extend(self.read(len));
        let answer = self
            .fake
            .proof(&proof)
            .expect("the client proves the password");
        self.write(&answer);
        self.write(&[0, 0, 0, 0]);
        assert_eq!(self.read(1), [0xc1]);
    }

    fn start_encryption(&mut self) {
        let prelude = self.read(90);
        assert_eq!(prelude[0], 0x21, "ViewerInfo");
        assert_eq!(
            prelude[70..78],
            client::auto_pasteboard(true),
            "AutoPasteboard(start)"
        );
        self.rekey();
    }

    // The prelude without the request to watch the pasteboard.
    fn start_encryption_unwatched(&mut self) {
        let prelude = self.read(82);
        assert_eq!(prelude[0], 0x21, "ViewerInfo");
        assert_eq!(prelude[70], 0x12, "SetEncryption next");
        self.rekey();
    }

    fn rekey(&mut self) {
        let rekey = self.fake.rekey();
        self.write(&rekey);
        assert_eq!(self.read(8), [0x12, 0, 0, 2, 0, 1, 0, 0]);
    }

    fn log_in(&mut self, init: &[u8]) {
        self.offer_key();
        self.prove();
        self.write(init);
        self.start_encryption();
    }

    fn send(&mut self, message: &[u8]) {
        let sealed = self.out.seal(message);
        self.write(&sealed);
    }

    fn update(&mut self, rects: &[Vec<u8>]) {
        let mut message = vec![0, 0];
        message.extend_from_slice(&(rects.len() as u16).to_be_bytes());
        for rect in rects {
            message.extend_from_slice(rect);
        }
        self.send(&message);
    }

    fn zlib_rect(&mut self, rect: Rect, pixels: &[u8]) -> Vec<u8> {
        let chunk = deflate(&mut self.zlib, pixels);
        let mut payload = (chunk.len() as u32).to_be_bytes().to_vec();
        payload.extend_from_slice(&chunk);
        rect_bytes(rect, 6, &payload)
    }

    // The next whole message the client sent, decrypted.
    fn message(&mut self) -> Vec<u8> {
        loop {
            if let Some(len) = message_len(&self.plain)
                && self.plain.len() >= len
            {
                return self.plain.drain(..len).collect();
            }
            let mut buffer = [0u8; 4096];
            let read = self.stream.read(&mut buffer).unwrap();
            assert!(read > 0, "the client closed the connection");
            let plain = self.inbound.open(&buffer[..read]);
            self.plain.extend(plain);
        }
    }

    fn messages(&mut self, count: usize) -> Vec<Vec<u8>> {
        (0..count).map(|_| self.message()).collect()
    }

    // What the connection's end looked like from here: an error for a reset, which may follow
    // the end of the stream that a disconnect sends first, or Ok(0) for a plain close.
    fn closing(&mut self) -> io::Result<usize> {
        let mut buffer = [0u8; 4096];
        let mut ended = None;
        loop {
            match self.stream.read(&mut buffer) {
                Ok(0) => {
                    // Now and then macOS reports a reset only as the end of the stream; the socket
                    // has no peer any more then, while after a plain close it still has one.
                    if self.stream.peer_addr().is_err() {
                        return Err(io::ErrorKind::ConnectionReset.into());
                    }
                    // The reset follows the end of the stream once the session thread drops the
                    // socket, which a loaded test machine can delay well past half a second.
                    let at = *ended.get_or_insert_with(Instant::now);
                    if at.elapsed() >= Duration::from_secs(5) {
                        return Ok(0);
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                Ok(_) => {}
                Err(error) => return Err(error),
            }
        }
    }
}

fn deflate(zlib: &mut Compress, data: &[u8]) -> Vec<u8> {
    let mut chunk = Vec::with_capacity(data.len() + 1024);
    let start = zlib.total_in();
    while ((zlib.total_in() - start) as usize) < data.len() || chunk.len() == chunk.capacity() {
        chunk.reserve(1024);
        let done = (zlib.total_in() - start) as usize;
        zlib.compress_vec(&data[done..], &mut chunk, FlushCompress::Sync)
            .unwrap();
    }
    chunk
}

fn message_len(plain: &[u8]) -> Option<usize> {
    let u16_at = |at: usize| {
        plain
            .get(at..at + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
    };
    let u32_at = |at: usize| {
        plain
            .get(at..at + 4)
            .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
    };
    Some(match *plain.first()? {
        0x00 => 20,
        0x02 => 4 + 4 * usize::from(u16_at(2)?),
        0x03 => 10,
        0x04 => 8,
        0x05 => 6,
        0x09 => 16,
        0x0a => 4,
        0x0b => 8,
        0x0d => 8,
        0x10 => 18,
        0x15 => 8,
        0x17 | 0x1a => 4 + usize::from(u16_at(2)?),
        0x1f => 16 + u32_at(12)? as usize,
        other => panic!("unexpected message {other:#04x}"),
    })
}

fn rect_bytes(rect: Rect, encoding: i32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for v in [rect.x, rect.y, rect.width, rect.height] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    out.extend_from_slice(&encoding.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

// One display, the main one, `width` × `height` pixels at 2x.
fn layout(width: u16, height: u16, flags: u32) -> Vec<u8> {
    layout_at(width, height, flags, 2.0)
}

fn layout_at(width: u16, height: u16, flags: u32, density: f64) -> Vec<u8> {
    let mut body = Vec::new();
    for v in [5, width / 2, height / 2, width, height] {
        body.extend_from_slice(&v.to_be_bytes());
    }
    body.extend_from_slice(&u32::MAX.to_be_bytes());
    body.extend_from_slice(&flags.to_be_bytes());
    body.extend_from_slice(&1u16.to_be_bytes());
    body.extend_from_slice(&density.to_be_bytes());
    body.extend_from_slice(&1.0f64.to_be_bytes());
    body.extend_from_slice(&1u32.to_be_bytes());
    for v in [0, 0, height / 2, width / 2, 0, 0, height, width] {
        body.extend_from_slice(&v.to_be_bytes());
    }
    body.extend_from_slice(&1u32.to_be_bytes());
    body.extend_from_slice(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
    let mut payload = (body.len() as u16).to_be_bytes().to_vec();
    payload.extend_from_slice(&body);
    rect_bytes(Rect::default(), 0x451, &payload)
}

fn pattern(rect: Rect, seed: u32) -> Vec<u8> {
    (0..rect.area() as u32 * 4)
        .map(|i| (i.wrapping_mul(2_654_435_761).wrapping_add(seed) >> 24) as u8 & 0xf0)
        .collect()
}

fn misc_status(code: u8) -> [u8; 8] {
    [0x14, 0, 0, 4, 0, 1, 0, code]
}

fn fingerprint(mac: &FakeMac) -> [u8; 32] {
    *Fingerprint::of_der(&mac.der()).as_bytes()
}

// The framebuffer as the renderer sees it, and the rectangles it was told about.
fn locked_frame(client: &Client) -> (Vec<u8>, Vec<CueRect>, CueFrame) {
    let mut frame = CueFrame::default();
    assert!(unsafe { cue_client_lock_frame(client.handle, &mut frame) });
    let pixels =
        unsafe { std::slice::from_raw_parts(frame.pixels, frame.stride * frame.height as usize) }
            .to_vec();
    let dirty = unsafe { std::slice::from_raw_parts(frame.dirty, frame.dirty_count) }.to_vec();
    unsafe { cue_client_unlock_frame(client.handle) };
    (pixels, dirty, frame)
}

#[test]
fn streams_a_session_through_the_c_interface() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(port, Options::default());
    let mut mac = Mac::accept(&listener);
    mac.offer_key();
    let key = fingerprint(&mac.fake);
    assert_eq!(
        client.wait_for("key", |s| matches!(s, Seen::Key(_))),
        Seen::Key(key)
    );
    mac.prove();
    mac.write(&server_init(0x52));
    mac.start_encryption();
    assert_eq!(
        client.wait_for("session", |s| matches!(s, Seen::Session { .. })),
        Seen::Session {
            name: "Studio Mac".into(),
            key,
            width: 2940,
            height: 1846
        }
    );
    assert_eq!(
        mac.messages(2),
        [
            SET_PIXEL_FORMAT_BGRX.to_vec(),
            Encodings::standard(Quality::Full).message()
        ]
    );
    client.wait_for("quality", |s| *s == Seen::Quality(CueQuality::FULL));
    assert_eq!(
        client.states(),
        [
            CueState::CONNECTING,
            CueState::LOGGING_IN,
            CueState::STREAMING
        ]
    );

    let (width, height) = (1280u16, 720u16);
    let fb = Rect::new(0, 0, width, height);
    let mut rects = vec![layout(width, height, 0x4)];
    let mut expected = vec![0u8; usize::from(width) * usize::from(height) * 4];
    for strip in 0..height.div_ceil(64) {
        let top = strip * 64;
        let rect = Rect::new(0, top, width, 64.min(height - top));
        let pixels = pattern(rect, u32::from(strip));
        let at = usize::from(top) * usize::from(width) * 4;
        expected[at..at + pixels.len()].copy_from_slice(&pixels);
        rects.push(mac.zlib_rect(rect, &pixels));
    }
    mac.update(&rects);
    let Seen::Layout {
        size,
        current,
        displays,
    } = client.wait_for("layout", |s| matches!(s, Seen::Layout { .. }))
    else {
        unreachable!()
    };
    assert_eq!((size, current), ((1280, 720), CUE_ALL_DISPLAYS));
    assert_eq!(
        displays,
        [(
            1,
            CueRect {
                x: 0,
                y: 0,
                width: 640,
                height: 360
            },
            CueRect::from(fb),
            2.0
        )]
    );
    client.wait_for("a frame", |s| *s == Seen::FrameReady);
    let (pixels, dirty, frame) = locked_frame(&client);
    assert_eq!((frame.width, frame.height, frame.stride), (1280, 720, 5120));
    assert_eq!(frame.generation, 1);
    assert_eq!(dirty, [CueRect::from(fb)]);
    assert!(pixels == expected, "the picture as the Mac sent it");
    assert_eq!(
        mac.messages(3),
        [
            SET_PIXEL_FORMAT_BGRX.to_vec(),
            auto_framebuffer_update(0, fb).to_vec(),
            framebuffer_update_request(false, fb).to_vec(),
        ]
    );

    // A small change, the metadata and the messages that come between updates.
    let small = Rect::new(100, 200, 37, 21);
    let pixels = pattern(small, 99);
    let rect = mac.zlib_rect(small, &pixels);
    let cursor_pixels: Vec<u8> = (0..4 * 4 * 5).map(|i| i as u8).collect();
    let mut cursor_zlib = Compress::new(Compression::new(6), true);
    let cursor = deflate(&mut cursor_zlib, &cursor_pixels);
    let mut cursor_payload = 7u32.to_be_bytes().to_vec();
    cursor_payload.extend_from_slice(&(cursor.len() as u32).to_be_bytes());
    cursor_payload.extend_from_slice(&cursor);
    let mut keyboard = vec![0, 0, 0, 0, 0, 1];
    keyboard.extend_from_slice(&(b"com.apple.keylayout.Czech".len() as u16).to_be_bytes());
    keyboard.extend_from_slice(b"com.apple.keylayout.Czech");
    let mut keyboard_payload = (keyboard.len() as u16).to_be_bytes().to_vec();
    keyboard_payload.extend_from_slice(&keyboard);
    mac.update(&[
        rect,
        rect_bytes(Rect::new(1, 2, 4, 4), 0x450, &cursor_payload),
        rect_bytes(Rect::new(30, 40, 0, 0), 0x44c, &[]),
        rect_bytes(Rect::default(), 0x455, &keyboard_payload),
    ]);
    mac.send(&misc_status(4));
    mac.send(&misc_status(2));
    mac.send(&[0x02]);
    let items = vec![Item::text("Příliš žluťoučký kůň")];
    let mut reply = pasteboard::send(&items, false).unwrap();
    reply[4..8].copy_from_slice(&42u32.to_be_bytes());
    mac.send(&reply);
    client.wait_for("a frame", |s| *s == Seen::FrameReady);
    let (all, dirty, frame) = locked_frame(&client);
    assert_eq!(dirty, [CueRect::from(small)]);
    assert_eq!(frame.generation, 1);
    let row = usize::from(small.width) * 4;
    for (y, line) in pixels.chunks_exact(row).enumerate() {
        let at = ((usize::from(small.y) + y) * 1280 + usize::from(small.x)) * 4;
        assert_eq!(&all[at..at + row], line);
    }
    let Seen::Cursor {
        id,
        size,
        hotspot,
        scale,
        bgra,
    } = client.wait_for("cursor", |s| matches!(s, Seen::Cursor { .. }))
    else {
        unreachable!()
    };
    assert_eq!((id, size, hotspot), (7, (4, 4), (1, 2)));
    assert_eq!(scale, 1.0, "in points, though the display is at 2x");
    assert_eq!(&bgra[..8], &[0, 1, 2, 64, 4, 5, 6, 65]);
    client.wait_for("pointer", |s| *s == Seen::CursorPosition(30, 40));
    client.wait_for("keyboard", |s| {
        *s == Seen::Keyboard("com.apple.keylayout.Czech".into(), true)
    });
    client.wait_for("status", |s| {
        *s == Seen::Status(CueStatus::PASTEBOARD_CHANGED)
    });
    client.wait_for("bell", |s| *s == Seen::Bell);
    assert_eq!(
        client.wait_for("pasteboard", |s| matches!(s, Seen::Pasteboard { .. })),
        Seen::Pasteboard {
            tag: 42,
            items: vec![vec![(
                pasteboard::UTF8_TEXT.into(),
                "Příliš žluťoučký kůň".as_bytes().to_vec()
            )]]
        }
    );
    assert!(
        !client.log.contains(&Seen::Status(4)),
        "the heartbeat is the core's own"
    );

    // Input, as the Mac decrypts it.
    let h = client.handle;
    unsafe {
        assert_eq!(cue_client_key(h, 0x61, true), CueResult::OK);
        assert_eq!(
            cue_client_pointer(h, 300, 400, CUE_BUTTON_RIGHT),
            CueResult::OK
        );
        assert_eq!(
            cue_client_click(h, 300, 400, CUE_BUTTON_LEFT, 2),
            CueResult::OK
        );
    }
    assert_eq!(mac.message(), client::key_event(0x61, true));
    assert_eq!(
        mac.message(),
        client::pointer_event(Buttons::RIGHT, 300, 400)
    );
    let click = mac.message();
    assert_eq!(click[..2], [0x10, 0x05]);
    let block = mac.inbound.decrypt_input_block(&click[2..]);
    assert_eq!(block[10..], [0xff, 0x01, 0x01, 0x2c, 0x01, 0x90]);

    let scroll = CueScroll {
        lines: [0, -3, 0],
        fixed_lines: [0, -196_608, 0],
        points: [0, -30, 0],
        phase: CueGesturePhase::CHANGED,
        momentum: CueMomentumPhase::NONE,
        count: 0,
        flags: CUE_SCROLL_CONTINUOUS,
        x: 10,
        y: 20,
    };
    let gesture = CueGestureScroll {
        dx: 1.5,
        dy: -2.0,
        dz: 0.0,
        phase: CueGesturePhase::BEGAN,
        mask: 4,
        natural: true,
        x: 5,
        y: 6,
    };
    unsafe {
        assert_eq!(cue_client_scroll(h, &scroll), CueResult::OK);
        assert_eq!(
            cue_client_magnify(h, 0.25, 7, 8, CueGesturePhase::ENDED, 4),
            CueResult::OK
        );
        assert_eq!(
            cue_client_rotate(h, -12.5, 7, 8, CueGesturePhase::BEGAN, 4),
            CueResult::OK
        );
        assert_eq!(cue_client_smart_magnify(h, 9, 10), CueResult::OK);
        assert_eq!(cue_client_quick_look(h, 11, 12), CueResult::OK);
        assert_eq!(
            cue_client_gesture_series(h, true, CUE_GESTURE_SERIES_SCROLL, 1, 2),
            CueResult::OK
        );
        assert_eq!(cue_client_gesture_scroll(h, &gesture), CueResult::OK);
        let source = b"com.apple.keylayout.ABC";
        assert_eq!(
            cue_client_set_input_source(h, CueBytes::of(source)),
            CueResult::OK
        );
        assert_eq!(cue_client_set_mode(h, CueMode::OBSERVE), CueResult::OK);
        assert_eq!(cue_client_pasteboard_watch(h, false), CueResult::OK);
        assert_eq!(cue_client_pasteboard_fetch(h, true, 9), CueResult::OK);
        let flavors = [CueFlavor {
            name: CueBytes::of(pasteboard::UTF8_TEXT.as_bytes()),
            data: CueBytes::of(b"hello"),
        }];
        let items = [CuePasteboardItem {
            flavors: flavors.as_ptr(),
            flavor_count: 1,
        }];
        assert_eq!(
            cue_client_pasteboard_send(h, items.as_ptr(), 1, false),
            CueResult::OK
        );
    }
    assert_eq!(
        mac.message(),
        client::scroll_wheel(&ScrollWheel {
            lines: [0, -3, 0],
            fixed_lines: [0, -196_608, 0],
            points: [0, -30, 0],
            phase: GesturePhase::Changed,
            momentum: MomentumPhase::None,
            count: 0,
            flags: client::ScrollFlags::CONTINUOUS,
            x: 10,
            y: 20,
        })
    );
    assert_eq!(
        mac.message(),
        client::magnify(0.25, 7, 8, GesturePhase::Ended, 4)
    );
    assert_eq!(
        mac.message(),
        client::rotate(-12.5, 7, 8, GesturePhase::Began, 4)
    );
    assert_eq!(mac.message(), client::smart_magnify(9, 10));
    assert_eq!(mac.message(), client::quick_look(11, 12));
    assert_eq!(
        mac.message(),
        client::gesture_series_begin(client::GESTURE_SERIES_SCROLL, 1, 2)
    );
    assert_eq!(
        mac.message(),
        client::gesture_scroll(1.5, -2.0, 0.0, true, GesturePhase::Began, 4, 5, 6)
    );
    assert_eq!(
        mac.message(),
        client::set_keyboard_input_source("com.apple.keylayout.ABC").unwrap()
    );
    assert_eq!(mac.message(), client::set_mode(client::Mode::Observe));
    assert_eq!(mac.message(), client::auto_pasteboard(false));
    assert_eq!(mac.message(), pasteboard::fetch(true, 9));
    assert_eq!(
        mac.message(),
        pasteboard::send(&[Item::text("hello")], false).unwrap()
    );

    // The controls.
    unsafe {
        assert_eq!(cue_client_pause(h), CueResult::OK);
        assert_eq!(cue_client_resume(h), CueResult::OK);
        assert_eq!(cue_client_refresh(h), CueResult::OK);
        assert_eq!(
            cue_client_select_display(h, CueDisplaySelection::ALL, 0),
            CueResult::OK
        );
        assert_eq!(
            cue_client_set_quality(h, CueQuality::ADAPTIVE),
            CueResult::OK
        );
    }
    assert_eq!(
        mac.messages(6),
        [
            auto_framebuffer_update(PUSH_PAUSED, fb).to_vec(),
            auto_framebuffer_update(0, fb).to_vec(),
            framebuffer_update_request(false, fb).to_vec(),
            framebuffer_update_request(false, fb).to_vec(),
            client::set_display(client::DisplaySelection::All).to_vec(),
            Encodings::standard(Quality::Adaptive).message(),
        ]
    );
    client.wait_for("quality", |s| *s == Seen::Quality(CueQuality::ADAPTIVE));
    mac.update(&[layout_at(width, height, 0x4, 1.0)]);
    client.wait_for("layout", |s| matches!(s, Seen::Layout { .. }));
    assert!(
        !client
            .pending
            .iter()
            .any(|s| matches!(s, Seen::Cursor { .. })),
        "a layout of another density leaves the shape as it was"
    );

    unsafe { cue_client_disconnect(h) };
    assert_eq!(client.ended().0, CueEnd::DISCONNECTED);
    let reset = mac.closing().unwrap_err();
    assert_eq!(reset.kind(), io::ErrorKind::ConnectionReset);
    unsafe {
        assert_eq!(cue_client_key(h, 0x61, false), CueResult::NOT_CONNECTED);
        assert_eq!(cue_client_pause(h), CueResult::NOT_CONNECTED);
    }
    let (_, _, frame) = locked_frame(&client);
    assert_eq!(frame.width, 1280, "the last picture stays readable");
    client.free();
}

#[test]
fn the_decoder_waits_while_the_renderer_holds_the_frame() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(port, Options::default());
    let mut mac = Mac::accept(&listener);
    mac.log_in(&server_init(0x52));
    mac.messages(2);
    mac.update(&[layout(64, 64, 0x4)]);
    client.wait_for("a frame", |s| *s == Seen::FrameReady);
    let mut frame = CueFrame::default();
    assert!(unsafe { cue_client_lock_frame(client.handle, &mut frame) });
    assert!(
        !unsafe { cue_client_lock_frame(client.handle, &mut frame) },
        "one lock at a time"
    );
    let rect = Rect::new(0, 0, 64, 8);
    let strip = mac.zlib_rect(rect, &pattern(rect, 1));
    mac.update(&[strip]);
    client.quiet_for(Duration::from_millis(300), |s| *s == Seen::FrameReady);
    unsafe { cue_client_unlock_frame(client.handle) };
    client.wait_for("a frame", |s| *s == Seen::FrameReady);
    let (_, dirty, _) = locked_frame(&client);
    assert_eq!(dirty, [CueRect::from(rect)]);
    drop(mac);
    assert_eq!(client.ended().0, CueEnd::CLOSED);
    client.free();
}

#[test]
fn a_client_that_does_not_share_the_pasteboard_never_asks_the_mac_to_watch_it() {
    let _serial = serial();
    let (listener, port) = listen();
    let options = Options {
        watch_pasteboard: false,
        ..Options::default()
    };
    let mut client = Client::connect(port, options);
    let h = client.handle;
    let mut mac = Mac::accept(&listener);
    mac.offer_key();
    mac.prove();
    mac.write(&server_init(0x52));
    mac.start_encryption_unwatched();
    mac.messages(2);
    let fb = Rect::new(0, 0, 1280, 720);
    let armed = [
        auto_framebuffer_update(0, fb).to_vec(),
        framebuffer_update_request(false, fb).to_vec(),
    ];
    // A layout off the console would have the core ask again.
    mac.update(&[layout(1280, 720, 0x1)]);
    assert_eq!(mac.message(), SET_PIXEL_FORMAT_BGRX.to_vec());
    assert_eq!(mac.messages(2), armed);

    assert_eq!(
        unsafe { cue_client_pasteboard_watch(h, true) },
        CueResult::OK
    );
    assert_eq!(mac.message(), client::auto_pasteboard(true));
    mac.update(&[layout(1280, 720, 0x1)]);
    assert_eq!(mac.message(), client::auto_pasteboard(true));
    assert_eq!(mac.messages(2), armed);

    assert_eq!(
        unsafe { cue_client_pasteboard_watch(h, false) },
        CueResult::OK
    );
    assert_eq!(mac.message(), client::auto_pasteboard(false));
    mac.update(&[layout(1280, 720, 0x1)]);
    assert_eq!(mac.messages(2), armed);
    mac.send(&misc_status(1));
    drop(mac);
    assert_eq!(client.ended().0, CueEnd::SESSION_ENDED);
    client.free();
}

#[test]
fn a_client_that_stops_sharing_the_pasteboard_during_the_login_keeps_it_from_the_prelude() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(port, Options::default());
    let h = client.handle;
    let mut mac = Mac::accept(&listener);
    mac.offer_key();
    client.wait_for("key", |s| matches!(s, Seen::Key(_)));
    assert_eq!(
        unsafe { cue_client_pasteboard_watch(h, false) },
        CueResult::NOT_CONNECTED,
        "nothing to send it on yet"
    );
    mac.prove();
    mac.write(&server_init(0x52));
    mac.start_encryption_unwatched();
    assert_eq!(
        mac.messages(2),
        [
            SET_PIXEL_FORMAT_BGRX.to_vec(),
            Encodings::standard(Quality::Full).message()
        ]
    );
    drop(mac);
    assert_eq!(client.ended().0, CueEnd::CLOSED);
    client.free();
}

#[test]
fn a_silent_mac_is_reported_and_one_without_a_layout_is_armed_anyway() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(port, Options::default());
    let mut mac = Mac::accept(&listener);
    let mut init = server_init(0x52);
    init[30..46].fill(0);
    mac.log_in(&init);
    mac.messages(2);
    mac.send(&misc_status(4));
    let started = Instant::now();
    let fb = Rect::new(0, 0, 2940, 1846);
    assert_eq!(
        mac.messages(3),
        [
            SET_PIXEL_FORMAT_BGRX.to_vec(),
            auto_framebuffer_update(0, fb).to_vec(),
            framebuffer_update_request(false, fb).to_vec(),
        ],
        "armed over ServerInit's size after 5 s without a layout"
    );
    assert!(started.elapsed() >= Duration::from_millis(4500));
    assert_eq!(
        unsafe { cue_client_key(client.handle, 0x61, true) },
        CueResult::UNSUPPORTED,
        "this Mac's ServerInit accepts no input"
    );
    client.wait_for("silence", |s| *s == Seen::State(CueState::NOT_RESPONDING));
    assert!(started.elapsed() >= Duration::from_millis(7500));
    mac.send(&misc_status(4));
    client.wait_for("life", |s| *s == Seen::State(CueState::STREAMING));
    mac.send(&misc_status(1));
    drop(mac);
    assert_eq!(client.ended().0, CueEnd::SESSION_ENDED);
    client.free();
}

#[test]
fn a_mac_silent_for_long_is_given_up_on() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(port, Options::default());
    let mut mac = Mac::accept(&listener);
    mac.log_in(&server_init(0x52));
    mac.messages(2);
    mac.update(&[layout(64, 64, 0x4)]);
    mac.send(&misc_status(4));
    let started = Instant::now();
    client.wait_for("silence", |s| *s == Seen::State(CueState::NOT_RESPONDING));
    let Seen::Ended(code, message) = client.wait_within(Duration::from_secs(30), "the end", |s| {
        matches!(s, Seen::Ended(..))
    }) else {
        unreachable!()
    };
    assert_eq!(code, CueEnd::TIMED_OUT, "{message}");
    assert!(started.elapsed() >= Duration::from_millis(27_500));
    drop(mac);
    client.free();
}

#[test]
fn a_rejected_key_ends_the_login_before_the_user_name_leaves() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(
        port,
        Options {
            verdict: CueKeyVerdict::REJECT,
            ..Options::default()
        },
    );
    let mut mac = Mac::accept(&listener);
    mac.offer_key();
    let (code, message) = client.ended();
    assert_eq!(code, CueEnd::KEY_REJECTED, "{message}");
    assert!(
        matches!(mac.closing(), Err(e) if e.kind() == io::ErrorKind::ConnectionReset),
        "reset without a byte more"
    );
    client.free();
}

#[test]
fn a_deferred_key_waits_for_the_answer() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(
        port,
        Options {
            verdict: CueKeyVerdict::DEFER,
            ..Options::default()
        },
    );
    let mut mac = Mac::accept(&listener);
    mac.offer_key();
    client.wait_for("key", |s| matches!(s, Seen::Key(_)));
    thread::sleep(Duration::from_millis(100));
    assert_eq!(
        unsafe { cue_client_trust_key(client.handle, true) },
        CueResult::OK
    );
    mac.prove();
    mac.write(&server_init(0x52));
    mac.start_encryption();
    client.wait_for("session", |s| matches!(s, Seen::Session { .. }));
    unsafe { cue_client_disconnect(client.handle) };
    assert_eq!(client.ended().0, CueEnd::DISCONNECTED);
    client.free();
}

#[test]
fn a_pinned_key_is_checked_without_asking() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(
        port,
        Options {
            pinned: Some([7; 32]),
            ..Options::default()
        },
    );
    let mut mac = Mac::accept(&listener);
    mac.offer_key();
    assert_eq!(client.ended().0, CueEnd::PINNED_KEY_MISMATCH);
    assert!(!client.log.iter().any(|s| matches!(s, Seen::Key(_))));
    client.free();

    let pinned = fingerprint(&FakeMac::new());
    let mut client = Client::connect(
        port,
        Options {
            pinned: Some(pinned),
            verdict: CueKeyVerdict::REJECT,
            ..Options::default()
        },
    );
    let mut mac = Mac::accept(&listener);
    mac.log_in(&server_init(0x52));
    client.wait_for("session", |s| matches!(s, Seen::Session { .. }));
    assert!(!client.log.iter().any(|s| matches!(s, Seen::Key(_))));
    drop(mac);
    assert_eq!(client.ended().0, CueEnd::CLOSED);
    client.free();
}

#[test]
fn a_session_of_ones_own_logs_in_again_on_a_new_connection() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(
        port,
        Options {
            display: CueDisplaySelection::MAIN,
            ..Options::default()
        },
    );
    let mut first = Mac::accept(&listener);
    first.offer_key();
    first.prove();
    first.write(&server_init(0x56));
    first.write(&prompt(0b101, "carol"));
    assert_eq!(first.closing().unwrap(), 0, "closed normally, not reset");

    let mut mac = Mac::accept(&listener);
    mac.offer_key();
    mac.prove();
    mac.write(&server_init(0x56));
    mac.write(&prompt(0b101, "carol"));
    let reply = mac.read(202);
    assert_eq!(&reply[..10], &[0, 200, 0, 2, 0, 0, 0, 0, 2, 0]);
    assert_eq!(
        mac.fake.decrypt_session_field(&reply[0x4a..0x8a]),
        USER.as_bytes()
    );
    assert_eq!(
        mac.fake.decrypt_session_field(&reply[0x8a..0xca]),
        vector("srp_password")
    );
    mac.write(&live_acknowledgement());
    mac.start_encryption();
    client.wait_for("streaming", |s| *s == Seen::State(CueState::STREAMING));
    assert_eq!(
        client.states(),
        [
            CueState::CONNECTING,
            CueState::LOGGING_IN,
            CueState::RECONNECTING,
            CueState::STREAMING
        ]
    );
    assert_eq!(
        client
            .log
            .iter()
            .filter(|s| matches!(s, Seen::Key(_)))
            .count(),
        1,
        "the second connection must present the same key, unasked"
    );
    mac.messages(2);
    unsafe { cue_client_disconnect(client.handle) };
    assert_eq!(client.ended().0, CueEnd::DISCONNECTED);
    client.free();
}

#[test]
fn sharing_the_console_waits_for_the_person_at_the_mac() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(
        port,
        Options {
            session: CueSession::CONSOLE,
            ..Options::default()
        },
    );
    let mut mac = Mac::accept(&listener);
    mac.offer_key();
    mac.prove();
    mac.write(&server_init(0x56));
    mac.write(&prompt(0b101, "carol"));
    assert_eq!(&mac.read(74)[..4], &[0, 72, 0, 2]);
    client.wait_for("approval", |s| {
        *s == Seen::State(CueState::AWAITING_APPROVAL)
    });
    mac.write(&live_acknowledgement());
    mac.start_encryption();
    client.wait_for("streaming", |s| *s == Seen::State(CueState::STREAMING));
    drop(mac);
    assert_eq!(client.ended().0, CueEnd::CLOSED);
    client.free();
}

#[test]
fn a_disconnect_ends_a_login_that_waits_on_the_mac() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(port, Options::default());
    let mut mac = Mac::accept(&listener);
    client.wait_for("logging in", |s| *s == Seen::State(CueState::LOGGING_IN));
    let started = Instant::now();
    unsafe { cue_client_disconnect(client.handle) };
    assert_eq!(client.ended().0, CueEnd::DISCONNECTED);
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(mac.closing().is_err(), "reset");
    client.free();
}

#[test]
fn a_disconnect_ends_an_input_write_blocked_on_a_mac_that_stopped_reading() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(port, Options::default());
    let mut mac = Mac::accept(&listener);
    mac.log_in(&server_init(0x52));
    mac.messages(2);
    // The handle crosses to the writing thread as a number; the test frees it only after the
    // thread is done.
    let handle = client.handle as usize;
    let sent = Arc::new(AtomicU64::new(0));
    let (done, finished) = mpsc::channel();
    let writer = {
        let sent = Arc::clone(&sent);
        thread::spawn(move || {
            loop {
                let result = unsafe { cue_client_key(handle as *mut CueClient, 0x61, true) };
                if result != CueResult::OK {
                    let _ = done.send((result, Instant::now()));
                    return;
                }
                sent.fetch_add(1, Ordering::Relaxed);
            }
        })
    };
    // Blocked once the socket buffers are full and no write has gone through for a while.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut seen = 0;
    loop {
        thread::sleep(Duration::from_millis(300));
        let now = sent.load(Ordering::Relaxed);
        if now == seen && now > 0 {
            break;
        }
        seen = now;
        assert!(Instant::now() < deadline, "the writes never blocked");
    }
    assert!(finished.try_recv().is_err(), "the write is still blocked");
    let started = Instant::now();
    unsafe { cue_client_disconnect(client.handle) };
    let (result, at) = finished
        .recv_timeout(Duration::from_secs(1))
        .expect("the blocked write returned within 1 s");
    assert_eq!(result, CueResult::NOT_CONNECTED);
    assert!(at.duration_since(started) < Duration::from_secs(1));
    writer.join().unwrap();
    assert_eq!(client.ended().0, CueEnd::DISCONNECTED);
    drop(mac);
    client.free();
}

#[test]
fn a_mac_that_is_not_there_is_unreachable() {
    let _serial = serial();
    let (listener, port) = listen();
    drop(listener);
    let mut client = Client::connect(port, Options::default());
    assert_eq!(client.ended().0, CueEnd::UNREACHABLE);
    client.free();
}

#[test]
fn a_client_freed_from_its_last_callback_ends_cleanly() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(port, Options::default());
    client
        .recorder
        .free_on_end
        .store(client.handle, Ordering::SeqCst);
    let mac = Mac::accept(&listener);
    drop(mac);
    assert_eq!(client.ended().0, CueEnd::CLOSED_DURING_LOGIN);
    client.handle = ptr::null_mut();
    assert_no_client_left();
    drop(client);
}

#[test]
fn a_client_freed_while_it_runs_calls_back_no_more() {
    let _serial = serial();
    let (listener, port) = listen();
    let mut client = Client::connect(port, Options::default());
    let mut mac = Mac::accept(&listener);
    client.wait_for("logging in", |s| *s == Seen::State(CueState::LOGGING_IN));
    unsafe { cue_client_free(client.handle) };
    client.handle = ptr::null_mut();
    assert_no_client_left();
    assert!(mac.closing().is_err(), "reset");
    while let Ok(seen) = client.seen.try_recv() {
        assert!(!matches!(seen, Seen::Ended(..)), "no callback after free");
    }
}

#[test]
fn invalid_arguments_are_refused() {
    let _serial = serial();
    let password = b"secret";
    let valid = || CueConfig {
        host: CueBytes::of(b"127.0.0.1"),
        user: CueBytes::of(b"alice"),
        password: CueBytes::of(password),
        pinned_key: ptr::null(),
        port: 1,
        session: CueSession::OWN,
        quality: CueQuality::FULL,
        display: CueDisplaySelection::MAIN,
        display_id: 0,
        watch_pasteboard: true,
    };
    let invalid = [
        CueConfig {
            host: CueBytes::of(b""),
            ..valid()
        },
        CueConfig {
            user: CueBytes::of(&[0xff]),
            ..valid()
        },
        CueConfig {
            password: CueBytes::of(&[0xc3]),
            ..valid()
        },
        CueConfig {
            password: CueBytes {
                data: ptr::null(),
                len: 3,
            },
            ..valid()
        },
        CueConfig { port: 0, ..valid() },
        CueConfig {
            session: 2,
            ..valid()
        },
        CueConfig {
            quality: 0,
            ..valid()
        },
        CueConfig {
            quality: 3,
            ..valid()
        },
        CueConfig {
            display: 4,
            ..valid()
        },
    ];
    let callbacks = CueCallbacks::default();
    for config in &invalid {
        assert!(unsafe { cue_client_new(config, &callbacks, ptr::null_mut()) }.is_null());
    }
    assert!(unsafe { cue_client_new(ptr::null(), &callbacks, ptr::null_mut()) }.is_null());
    assert!(unsafe { cue_client_new(&valid(), ptr::null(), ptr::null_mut()) }.is_null());
    let none = ptr::null_mut();
    let mut frame = CueFrame::default();
    unsafe {
        assert_eq!(cue_client_key(none, 1, true), CueResult::INVALID_ARGUMENT);
        assert_eq!(cue_client_pause(none), CueResult::INVALID_ARGUMENT);
        assert_eq!(
            cue_client_scroll(none, ptr::null()),
            CueResult::INVALID_ARGUMENT
        );
        assert!(!cue_client_lock_frame(none, &mut frame));
        cue_client_unlock_frame(none);
        cue_client_disconnect(none);
        cue_client_free(none);
    }

    // A client without callbacks and without a Mac to talk to.
    let (listener, port) = listen();
    drop(listener);
    let config = CueConfig { port, ..valid() };
    let handle = unsafe { cue_client_new(&config, &callbacks, ptr::null_mut()) };
    assert!(!handle.is_null());
    unsafe {
        assert_eq!(
            cue_client_select_display(handle, 9, 0),
            CueResult::INVALID_ARGUMENT
        );
        assert_eq!(
            cue_client_set_quality(handle, 0),
            CueResult::INVALID_ARGUMENT
        );
        assert_eq!(
            cue_client_set_quality(handle, 9),
            CueResult::INVALID_ARGUMENT
        );
        assert_eq!(cue_client_set_mode(handle, 9), CueResult::INVALID_ARGUMENT);
        assert_eq!(
            cue_client_click(handle, 1, 1, CUE_BUTTON_LEFT, 8),
            CueResult::INVALID_ARGUMENT
        );
        assert_eq!(
            cue_client_scroll(handle, ptr::null()),
            CueResult::INVALID_ARGUMENT
        );
        assert_eq!(
            cue_client_pasteboard_send(handle, ptr::null(), 1, false),
            CueResult::INVALID_ARGUMENT
        );
        assert_eq!(
            cue_client_set_input_source(handle, CueBytes::of(b"")),
            CueResult::INVALID_ARGUMENT
        );
        assert!(!cue_client_lock_frame(handle, &mut frame), "no picture yet");
        assert!(!cue_client_lock_frame(handle, ptr::null_mut()));
        cue_client_free(handle);
    }
    assert_no_client_left();
}
