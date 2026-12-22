// A Mac for trying a client without one: a development tool, never shipped. It listens on
// 127.0.0.1 alone, logs a client in with the test account of the known-answer vectors (user
// `alice`, password `correct horse battery staple`, a key of the tests' own), lays out one or two
// displays and streams a picture made up as it goes, or replays a recording of `screenctl stream`,
// with the pointer's shape and position, and prints the input the client sends as the Mac reads
// it. On an emulator, `adb reverse tcp:5900 tcp:<port>` lets the app reach it at 127.0.0.1. It
// exits by itself after `--seconds`.
//
//   cargo run -p cue-ffi --example fake_mac -- [--port 5901] [--displays 1|2] [--still]
//       [--blink] [--replay FILE] [--seconds 900]

#[path = "../../rfb/tests/support/mod.rs"]
mod support;

use std::f64::consts::TAU;
use std::fs;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use cue_rfb::Fingerprint;
use flate2::{Compress, Compression, FlushCompress};
use support::{FakeMac, LIVE_WRONG_PASSWORD, MacRecords};

const FRAME: Duration = Duration::from_millis(33);
const HEARTBEAT: Duration = Duration::from_secs(2);
const LOGIN_TIMEOUT: Duration = Duration::from_secs(30);
const MAIN_ID: u32 = 1;
const SECOND_ID: u32 = 7;
const CURSOR_ID: u32 = 3;
const PIXEL_FORMAT: [u8; 16] = [32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0];

struct Options {
    port: u16,
    displays: usize,
    still: bool,
    blink: bool,
    replay: Option<PathBuf>,
    seconds: u64,
}

fn main() {
    let options = match parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("fake_mac: {message}");
            eprintln!(
                "usage: fake_mac [--port N] [--displays 1|2] [--still] [--blink] [--replay FILE] \
                 [--seconds N]"
            );
            process::exit(2);
        }
    };
    let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, options.port)) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!(
                "fake_mac: cannot listen on 127.0.0.1:{}: {error}",
                options.port
            );
            process::exit(1);
        }
    };
    let seconds = options.seconds;
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(seconds));
        println!("fake_mac: {seconds} s are up");
        process::exit(0);
    });
    let fingerprint = Fingerprint::of_der(&FakeMac::new().der());
    let hex: Vec<String> = fingerprint
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();
    println!(
        "fake_mac: listening on 127.0.0.1:{}, user {}, password \"correct horse battery staple\"",
        options.port,
        support::USER
    );
    println!("fake_mac: key SHA-256 {}", hex.join(":"));
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        println!("fake_mac: a client connected");
        match serve(stream, &options) {
            Ok(()) => println!("fake_mac: the client left"),
            Err(error) => println!("fake_mac: the connection ended: {error}"),
        }
    }
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        port: 5901,
        displays: 2,
        still: false,
        blink: false,
        replay: None,
        seconds: 900,
    };
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--port" => {
                options.port = value("--port")?.parse().map_err(|_| "a port is a number")?
            }
            "--displays" => {
                options.displays = value("--displays")?
                    .parse()
                    .map_err(|_| "1 or 2 displays")?;
                if !(1..=2).contains(&options.displays) {
                    return Err("1 or 2 displays".into());
                }
            }
            "--still" => options.still = true,
            "--blink" => options.blink = true,
            "--replay" => options.replay = Some(PathBuf::from(value("--replay")?)),
            "--seconds" => {
                options.seconds = value("--seconds")?
                    .parse()
                    .map_err(|_| "seconds are a number")?;
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(options)
}

// What the client asked for, as the reading thread hands it to the writing one.
enum Request {
    Show(u32),
    Picture,
    Pointer(u16, u16),
}

fn serve(stream: TcpStream, options: &Options) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(LOGIN_TIMEOUT))?;
    let mut stream = stream;
    let recording = options.replay.as_ref().map(read_recording).transpose()?;
    let mut displays = displays(options.displays);
    let size = recording
        .as_ref()
        .map_or((displays[0].width, displays[0].height), |r| {
            (r.width, r.height)
        });
    if !log_in(&mut stream, size)? {
        return Ok(());
    }
    stream.set_read_timeout(None)?;
    let (sender, requests) = mpsc::channel();
    let reader = stream.try_clone()?;
    thread::spawn(move || read_requests(reader, &sender));
    let mut mac = Writer {
        stream,
        records: MacRecords::new(),
        zlib: Compress::new(Compression::new(1), true),
    };
    let result = match recording {
        Some(recording) => replay(&mut mac, &recording, &requests),
        None => stream_picture(&mut mac, &mut displays, options, &requests),
    };
    let _ = mac.stream.shutdown(Shutdown::Both);
    result
}

// False when the client's proof fails, which the Mac answers as it does a wrong password.
fn log_in(stream: &mut TcpStream, (width, height): (u16, u16)) -> io::Result<bool> {
    let mut fake = FakeMac::new();
    stream.write_all(b"RFB 003.889\n")?;
    if read(stream, 12)? != b"RFB 003.889\n" {
        return Err(io::Error::other("not a client of Screen Sharing"));
    }
    stream.write_all(&[2, 33, 36])?;
    read(stream, 15)?;
    stream.write_all(&fake.key_answer())?;
    let identity = read(stream, 654)?;
    println!(
        "fake_mac: the client logs in as {}",
        fake.identity(&identity)
    );
    stream.write_all(&fake.challenge())?;
    let mut proof = read(stream, 4)?;
    let len = support::be32(&proof) as usize;
    proof.extend(read(stream, len)?);
    let Ok(answer) = fake.proof(&proof) else {
        println!("fake_mac: the password is wrong");
        stream.write_all(&LIVE_WRONG_PASSWORD)?;
        return Ok(false);
    };
    stream.write_all(&answer)?;
    stream.write_all(&[0, 0, 0, 0])?;
    read(stream, 1)?;
    let mut init = support::server_init(0x52);
    init[..2].copy_from_slice(&width.to_be_bytes());
    init[2..4].copy_from_slice(&height.to_be_bytes());
    stream.write_all(&init)?;
    // ViewerInfo, AutoPasteboard when the client shares the pasteboard, and SetEncryption.
    read(stream, 70)?;
    let next = read(stream, 1)?;
    read(stream, if next[0] == 0x12 { 11 } else { 7 + 12 })?;
    stream.write_all(&fake.rekey())?;
    read(stream, 8)?;
    Ok(true)
}

fn read(stream: &mut TcpStream, len: usize) -> io::Result<Vec<u8>> {
    let mut out = vec![0; len];
    stream.read_exact(&mut out)?;
    Ok(out)
}

fn read_requests(mut stream: TcpStream, requests: &Sender<Request>) {
    let mut records = MacRecords::new();
    let mut plain = Vec::new();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let read = match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(read) => read,
        };
        plain.extend(records.open(&buffer[..read]));
        while let Some(len) = message_len(&plain) {
            if plain.len() < len {
                break;
            }
            let message: Vec<u8> = plain.drain(..len).collect();
            let request = match message[0] {
                0x0d if message[1] == 0 => Some(Request::Show(support::be32(&message[4..]))),
                0x0d => {
                    println!("fake_mac: SetDisplay(all) is not played; the display stays");
                    None
                }
                0x03 if message[1] == 0 => Some(Request::Picture),
                0x04 | 0x05 | 0x10 | 0x17 => {
                    log_input(&message, &records).map(|(x, y)| Request::Pointer(x, y))
                }
                _ => None,
            };
            if let Some(request) = request
                && requests.send(request).is_err()
            {
                return;
            }
        }
        if let Some(&kind) = plain.first()
            && !KNOWN_MESSAGES.contains(&kind)
        {
            println!("fake_mac: the client sent a message this tool does not know: {kind:#04x}");
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
    }
}

// The client's input as the Mac reads it, so that a gesture can be checked against what it sent:
// positions in framebuffer pixels, scroll distances in points, up and left positive. Returns where
// a pointer event or a click puts the pointer.
fn log_input(message: &[u8], records: &MacRecords) -> Option<(u16, u16)> {
    let u16_at = |at: usize| u16::from_be_bytes([message[at], message[at + 1]]);
    let i32_at = |at: usize| support::be32(&message[at..]) as i32;
    let f32_at = |at: usize| f32::from_bits(support::be32(&message[at..]));
    match message[0] {
        0x04 => {
            let keysym = support::be32(&message[4..]);
            let state = if message[1] != 0 { "down" } else { "up" };
            println!("fake_mac: key {} {state}", keysym_name(keysym));
            None
        }
        0x05 => {
            let (x, y) = (u16_at(2), u16_at(4));
            println!(
                "fake_mac: pointer at ({x}, {y}) buttons {:#04x}",
                message[1]
            );
            Some((x, y))
        }
        0x10 => {
            let count = if message[1] & 1 != 0 {
                format!("count {}", message[1] >> 1 & 7)
            } else {
                "no count".to_owned()
            };
            let block = records.decrypt_input_block(&message[2..18]);
            if block[10] == 0xff {
                let x = u16::from_be_bytes([block[12], block[13]]);
                let y = u16::from_be_bytes([block[14], block[15]]);
                println!(
                    "fake_mac: click at ({x}, {y}) buttons {:#04x} {count}",
                    block[11]
                );
                Some((x, y))
            } else if block[0] == 0xff {
                let keysym = u32::from_be_bytes([block[2], block[3], block[4], block[5]]);
                let state = if block[1] != 0 { "down" } else { "up" };
                println!("fake_mac: encrypted key {} {state}", keysym_name(keysym));
                None
            } else {
                println!("fake_mac: an encrypted input event without a marker");
                None
            }
        }
        0x17 => {
            match u16_at(6) {
                11 => println!(
                    "fake_mac: scroll ({}, {}) points, lines ({}, {}), at ({}, {}), phase {}, \
                     momentum {}, flags {:#x}",
                    i32_at(26),
                    i32_at(30),
                    u16_at(8) as i16,
                    u16_at(10) as i16,
                    u16_at(54),
                    u16_at(56),
                    phase_name(support::be32(&message[38..])),
                    momentum_name(support::be32(&message[42..])),
                    support::be32(&message[50..]),
                ),
                kind @ (1 | 2) => println!(
                    "fake_mac: gesture series of type {} {} at ({}, {})",
                    support::be32(&message[8..]),
                    if kind == 1 { "begins" } else { "ends" },
                    u16_at(12),
                    u16_at(14),
                ),
                8 => println!(
                    "fake_mac: gesture scroll ({}, {}), natural {}, phase {}, mask {}, at ({}, {})",
                    f32_at(8),
                    f32_at(12),
                    support::be32(&message[20..]) != 0,
                    phase_name(support::be32(&message[24..])),
                    support::be32(&message[28..]),
                    u16_at(32),
                    u16_at(34),
                ),
                kind => println!("fake_mac: event message of kind {kind}"),
            }
            None
        }
        _ => None,
    }
}

fn keysym_name(keysym: u32) -> String {
    let name = match keysym {
        0xff51 => "Left",
        0xff52 => "Up",
        0xff53 => "Right",
        0xff54 => "Down",
        0xffe3 => "Control_L",
        0xffe4 => "Control_R",
        0xffe1 => "Shift_L",
        0xffe7 => "Meta_L",
        0xffe9 => "Alt_L",
        0xffeb => "Super_L",
        0xff0d => "Return",
        0xff08 => "BackSpace",
        0xff09 => "Tab",
        0xff1b => "Escape",
        0xffff => "Delete",
        0xff50 => "Home",
        0xff57 => "End",
        0xff55 => "Prior",
        0xff56 => "Next",
        0xff8d => "KP_Enter",
        0xffbe..=0xffc9 => return format!("F{} ({keysym:#06x})", keysym - 0xffbe + 1),
        // Latin-1 is its own keysym, any other character 0x01000000 plus its code point.
        0x20..=0x7e | 0xa0..=0xff => {
            return format!("'{}' ({keysym:#06x})", char::from(keysym as u8));
        }
        0x0100_0100..=0x0110_ffff => {
            let shown = char::from_u32(keysym - 0x0100_0000).map_or_else(String::new, String::from);
            return format!("'{shown}' ({keysym:#010x})");
        }
        _ => return format!("{keysym:#06x}"),
    };
    format!("{name} ({keysym:#06x})")
}

fn phase_name(phase: u32) -> String {
    match phase {
        0 => "none".into(),
        1 => "began".into(),
        2 => "changed".into(),
        4 => "ended".into(),
        8 => "cancelled".into(),
        128 => "may begin".into(),
        other => other.to_string(),
    }
}

fn momentum_name(phase: u32) -> String {
    match phase {
        0 => "none".into(),
        1 => "began".into(),
        2 => "changed".into(),
        3 => "ended".into(),
        other => other.to_string(),
    }
}

const KNOWN_MESSAGES: [u8; 14] = [
    0x00, 0x02, 0x03, 0x04, 0x05, 0x09, 0x0a, 0x0b, 0x0d, 0x10, 0x15, 0x17, 0x1a, 0x1f,
];

// The length of the client's next message; None for one not yet long enough to tell, or of a type
// this tool does not know.
fn message_len(plain: &[u8]) -> Option<usize> {
    let u16_at = |at: usize| {
        plain
            .get(at..at + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
    };
    let u32_at = |at: usize| plain.get(at..at + 4).map(support::be32);
    Some(match *plain.first()? {
        0x00 => 20,
        0x02 => 4 + 4 * usize::from(u16_at(2)?),
        0x03 => 10,
        0x04 => 8,
        0x05 => 6,
        0x09 => 16,
        0x0a => 4,
        0x0b | 0x0d | 0x15 => 8,
        0x10 => 18,
        0x17 | 0x1a => 4 + usize::from(u16_at(2)?),
        0x1f => 16 + u32_at(12)? as usize,
        _ => return None,
    })
}

struct Writer {
    stream: TcpStream,
    records: MacRecords,
    zlib: Compress,
}

impl Writer {
    fn send(&mut self, message: &[u8]) -> io::Result<()> {
        let sealed = self.records.seal(message);
        self.stream.write_all(&sealed)
    }

    fn update(&mut self, rects: &[Vec<u8>]) -> io::Result<()> {
        if rects.is_empty() {
            return Ok(());
        }
        let mut message = vec![0, 0];
        message.extend_from_slice(&(rects.len() as u16).to_be_bytes());
        for rect in rects {
            message.extend_from_slice(rect);
        }
        self.send(&message)
    }

    fn heartbeat(&mut self) -> io::Result<()> {
        self.status(4)
    }

    fn status(&mut self, code: u8) -> io::Result<()> {
        self.send(&[0x14, 0, 0, 4, 0, 1, 0, code])
    }

    // Zlib rectangles of at most 256 rows, as the Mac sends a large area.
    fn picture(&mut self, display: &Display, area: Area) -> Vec<Vec<u8>> {
        let mut rects = Vec::new();
        let mut top = area.y;
        while top < area.y + area.height {
            let rows = (area.y + area.height - top).min(256);
            let band = Area {
                y: top,
                height: rows,
                ..area
            };
            let mut pixels = Vec::with_capacity(usize::from(band.width) * usize::from(rows) * 4);
            for y in band.y..band.y + band.height {
                let at = (usize::from(y) * usize::from(display.width) + usize::from(band.x)) * 4;
                pixels.extend_from_slice(&display.pixels[at..at + usize::from(band.width) * 4]);
            }
            let chunk = deflate(&mut self.zlib, &pixels);
            let mut payload = (chunk.len() as u32).to_be_bytes().to_vec();
            payload.extend_from_slice(&chunk);
            rects.push(rect_bytes(band, 6, &payload));
            top += rows;
        }
        rects
    }
}

fn deflate(zlib: &mut Compress, data: &[u8]) -> Vec<u8> {
    let mut chunk = Vec::with_capacity(data.len() / 4 + 1024);
    let start = zlib.total_in();
    while ((zlib.total_in() - start) as usize) < data.len() || chunk.len() == chunk.capacity() {
        chunk.reserve(64 * 1024);
        let done = (zlib.total_in() - start) as usize;
        if zlib
            .compress_vec(&data[done..], &mut chunk, FlushCompress::Sync)
            .is_err()
        {
            break;
        }
    }
    chunk
}

#[derive(Clone, Copy)]
struct Area {
    x: u16,
    y: u16,
    width: u16,
    height: u16,
}

impl Area {
    fn union(self, other: Area) -> Area {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Area {
            x,
            y,
            width: (self.x + self.width).max(other.x + other.width) - x,
            height: (self.y + self.height).max(other.y + other.height) - y,
        }
    }
}

fn rect_bytes(area: Area, encoding: i32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + payload.len());
    for v in [area.x, area.y, area.width, area.height] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    out.extend_from_slice(&encoding.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

// One display of the made-up Mac: its place in the Mac's arrangement and its picture, blue, green,
// red and an unused byte.
struct Display {
    id: u32,
    density: f64,
    // In points and in pixels, from the arrangement's top left.
    points: (u16, u16),
    left_points: u16,
    left_pixels: u16,
    width: u16,
    height: u16,
    background: Vec<u8>,
    pixels: Vec<u8>,
    square: Area,
}

fn displays(count: usize) -> Vec<Display> {
    let mut displays = vec![Display::new(MAIN_ID, 2.0, (1470, 923), 0, 0)];
    if count > 1 {
        displays.push(Display::new(SECOND_ID, 1.0, (1920, 1080), 1470, 2940));
    }
    displays
}

impl Display {
    fn new(id: u32, density: f64, points: (u16, u16), left_points: u16, left_pixels: u16) -> Self {
        let width = (f64::from(points.0) * density) as u16;
        let height = (f64::from(points.1) * density) as u16;
        let mut display = Self {
            id,
            density,
            points,
            left_points,
            left_pixels,
            width,
            height,
            background: Vec::new(),
            pixels: vec![0; usize::from(width) * usize::from(height) * 4],
            square: Area {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            },
        };
        display.paint_background();
        display.background = display.pixels.clone();
        display
    }

    fn set(&mut self, x: usize, y: usize, rgb: u32) {
        if x < usize::from(self.width) && y < usize::from(self.height) {
            let at = (y * usize::from(self.width) + x) * 4;
            self.pixels[at..at + 4].copy_from_slice(&[
                rgb as u8,
                (rgb >> 8) as u8,
                (rgb >> 16) as u8,
                0,
            ]);
        }
    }

    fn fill(&mut self, area: Area, rgb: u32) {
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                self.set(usize::from(x), usize::from(y), rgb);
            }
        }
    }

    fn restore(&mut self, area: Area) {
        for y in area.y..area.y + area.height {
            let at = (usize::from(y) * usize::from(self.width) + usize::from(area.x)) * 4;
            let len = usize::from(area.width) * 4;
            self.pixels[at..at + len].copy_from_slice(&self.background[at..at + len]);
        }
    }

    // Big text, colour swatches for checking red against blue, a known colour, fine lines that
    // shimmer when scaled badly, a frame around the display and lines of text-like stripes.
    fn paint_background(&mut self) {
        let (w, h) = (self.width, self.height);
        let base = if self.id == MAIN_ID {
            0x30_3030
        } else {
            0x10_2040
        };
        self.fill(
            Area {
                x: 0,
                y: 0,
                width: w,
                height: h,
            },
            base,
        );
        for x in 0..w {
            self.set(usize::from(x), 0, 0xff_ffff);
            self.set(usize::from(x), usize::from(h) - 1, 0xff_ffff);
        }
        for y in 0..h {
            self.set(0, usize::from(y), 0xff_ffff);
            self.set(usize::from(w) - 1, usize::from(y), 0xff_ffff);
        }
        let corner = 48;
        self.fill(
            Area {
                x: 1,
                y: 1,
                width: corner,
                height: corner,
            },
            0xff_0000,
        );
        self.fill(
            Area {
                x: w - corner - 1,
                y: 1,
                width: corner,
                height: corner,
            },
            0x00_ff00,
        );
        self.fill(
            Area {
                x: 1,
                y: h - corner - 1,
                width: corner,
                height: corner,
            },
            0x00_00ff,
        );
        self.fill(
            Area {
                x: w - corner - 1,
                y: h - corner - 1,
                width: corner,
                height: corner,
            },
            0xff_ff00,
        );
        let scale = if self.density > 1.0 { 12 } else { 6 };
        let number = if self.id == MAIN_ID { 1 } else { 2 };
        self.text(
            80,
            80,
            scale,
            &format!("FAKE MAC DISPLAY {number}"),
            0xff_ffff,
        );
        self.text(
            80,
            80 + 10 * scale,
            scale / 2,
            &format!("{w}X{h} PIXELS"),
            0xc0_c0c0,
        );
        let swatch = 160;
        let top = (80 + 16 * scale) as u16;
        for (i, rgb) in [0xff_0000, 0x00_ff00, 0x00_00ff, 0xff_ffff, 0x20_4080]
            .into_iter()
            .enumerate()
        {
            let x = 80 + i as u16 * (swatch + 24);
            self.fill(
                Area {
                    x,
                    y: top,
                    width: swatch,
                    height: swatch,
                },
                rgb,
            );
        }
        let lines = Area {
            x: 80,
            y: top + swatch + 40,
            width: 256,
            height: 256,
        };
        for y in lines.y..lines.y + lines.height {
            for x in lines.x..lines.x + lines.width {
                let rgb = if (x - lines.x) < 128 {
                    if x % 2 == 0 { 0xff_ffff } else { 0 }
                } else if (x + y) % 2 == 0 {
                    0xff_ffff
                } else {
                    0
                };
                self.set(usize::from(x), usize::from(y), rgb);
            }
        }
        let paragraph = lines.x + lines.width + 80;
        let row = if self.density > 1.0 { 36 } else { 18 };
        let mut y = lines.y;
        let mut seed = 0x2545_f491_u32 ^ self.id;
        while y + row < h - 120 {
            let mut x = paragraph;
            while x + 200 < w - 80 {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let word = 20 + (seed % 120) as u16;
                self.fill(
                    Area {
                        x,
                        y,
                        width: word.min(w - 80 - x),
                        height: row / 2,
                    },
                    0xd0_d0d0,
                );
                x += word + row / 2;
            }
            y += row;
        }
    }

    fn text(&mut self, x: usize, y: usize, scale: usize, text: &str, rgb: u32) {
        for (i, glyph) in text.chars().map(glyph).enumerate() {
            for (row, bits) in glyph.iter().enumerate() {
                for column in 0..5 {
                    if bits & (0x10 >> column) != 0 {
                        for dy in 0..scale {
                            for dx in 0..scale {
                                self.set(
                                    x + (i * 6 + column) * scale + dx,
                                    y + row * scale + dy,
                                    rgb,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    // The square that moves and the frame counter beside the text; the area they changed.
    fn animate(&mut self, frame: u64) -> Area {
        let side = self.height / 6;
        let phase = frame as f64 / 90.0 * TAU;
        let room = (
            f64::from(self.width - side - 2),
            f64::from(self.height - side - 2),
        );
        let square = Area {
            x: 1 + ((phase.cos() * 0.5 + 0.5) * room.0) as u16,
            y: 1 + ((phase.sin() * 0.5 + 0.5) * room.1) as u16,
            width: side,
            height: side,
        };
        let old = self.square;
        self.restore(old);
        self.fill(
            square,
            if self.id == MAIN_ID {
                0xff_8000
            } else {
                0x00_c0ff
            },
        );
        self.square = square;
        let scale = if self.density > 1.0 { 8 } else { 4 };
        let counter = Area {
            x: self.width - 80 - (8 * 6 * scale) as u16,
            y: 80,
            width: (8 * 6 * scale) as u16,
            height: (7 * scale) as u16,
        };
        self.restore(counter);
        self.text(
            usize::from(counter.x),
            80,
            scale,
            &format!("{:08}", frame % 100_000_000),
            0xff_ff00,
        );
        old.union(square).union(counter)
    }
}

fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'C' => [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e],
        'D' => [0x1e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1e],
        'E' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f],
        'F' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10],
        'I' => [0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f],
        'M' => [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11],
        'P' => [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10],
        'S' => [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e],
        'X' => [0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0a, 0x04, 0x04, 0x04, 0x04],
        '0' => [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
        '1' => [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
        '2' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
        '3' => [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
        '4' => [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
        '5' => [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
        '6' => [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
        '7' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
        '9' => [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
        _ => [0; 7],
    }
}

// The layout with `current` the display sent, its framebuffer the size of that display.
fn layout(displays: &[Display], current: &Display) -> Vec<u8> {
    let points_width = displays
        .iter()
        .map(|d| d.left_points + d.points.0)
        .max()
        .unwrap_or(0);
    let points_height = displays.iter().map(|d| d.points.1).max().unwrap_or(0);
    let mut body = Vec::new();
    for v in [
        5,
        points_width,
        points_height,
        current.width,
        current.height,
    ] {
        body.extend_from_slice(&v.to_be_bytes());
    }
    body.extend_from_slice(&current.id.to_be_bytes());
    body.extend_from_slice(&0u32.to_be_bytes());
    body.extend_from_slice(&(displays.len() as u16).to_be_bytes());
    for display in displays {
        body.extend_from_slice(&display.density.to_be_bytes());
        body.extend_from_slice(&1.0f64.to_be_bytes());
        body.extend_from_slice(&display.id.to_be_bytes());
        let (right_points, bottom_points) =
            (display.left_points + display.points.0, display.points.1);
        for v in [0, display.left_points, bottom_points, right_points] {
            body.extend_from_slice(&v.to_be_bytes());
        }
        for v in [
            0,
            display.left_pixels,
            display.height,
            display.left_pixels + display.width,
        ] {
            body.extend_from_slice(&v.to_be_bytes());
        }
        let flags = u32::from(display.id == MAIN_ID);
        body.extend_from_slice(&flags.to_be_bytes());
        body.extend_from_slice(&PIXEL_FORMAT);
    }
    let mut payload = (body.len() as u16).to_be_bytes().to_vec();
    payload.extend_from_slice(&body);
    rect_bytes(
        Area {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
        0x451,
        &payload,
    )
}

// An arrow of 12 × 19 points, white with a black edge, its hotspot at the tip; straight alpha.
fn cursor_shape() -> Vec<u8> {
    const OUTLINE: [(f64, f64); 7] = [
        (0.0, 0.0),
        (0.0, 16.0),
        (4.0, 12.5),
        (7.0, 18.5),
        (9.5, 17.5),
        (6.5, 11.5),
        (11.5, 11.5),
    ];
    let (width, height) = (12usize, 19usize);
    let inside = |x: f64, y: f64| {
        let mut odd = false;
        for i in 0..OUTLINE.len() {
            let (a, b) = (OUTLINE[i], OUTLINE[(i + 1) % OUTLINE.len()]);
            if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1) {
                odd = !odd;
            }
        }
        odd
    };
    let covered = |x: isize, y: isize| x >= 0 && y >= 0 && inside(x as f64 + 0.5, y as f64 + 0.5);
    let mut colour = Vec::with_capacity(width * height * 4);
    let mut alpha = Vec::with_capacity(width * height);
    for y in 0..height as isize {
        for x in 0..width as isize {
            let on = covered(x, y);
            let edge = on
                && [(-1, 0), (1, 0), (0, -1), (0, 1)]
                    .iter()
                    .any(|(dx, dy)| !covered(x + dx, y + dy));
            let value = if edge { 0 } else { 0xff };
            colour.extend_from_slice(&[value, value, value, 0]);
            alpha.push(if on { 0xff } else { 0 });
        }
    }
    colour.extend(alpha);
    let mut zlib = Compress::new(Compression::new(6), true);
    let chunk = deflate(&mut zlib, &colour);
    let mut payload = CURSOR_ID.to_be_bytes().to_vec();
    payload.extend_from_slice(&(chunk.len() as u32).to_be_bytes());
    payload.extend_from_slice(&chunk);
    rect_bytes(
        Area {
            x: 0,
            y: 0,
            width: width as u16,
            height: height as u16,
        },
        0x450,
        &payload,
    )
}

fn cursor_position(x: u16, y: u16) -> Vec<u8> {
    rect_bytes(
        Area {
            x,
            y,
            width: 0,
            height: 0,
        },
        0x44c,
        &[],
    )
}

fn stream_picture(
    mac: &mut Writer,
    displays: &mut [Display],
    options: &Options,
    requests: &Receiver<Request>,
) -> io::Result<()> {
    let mut current = 0;
    mac.update(&[layout(displays, &displays[current]), cursor_shape()])?;
    let started = Instant::now();
    let mut beat = Instant::now();
    let mut frame = 0u64;
    let mut hidden = false;
    let mut pointer: Option<(u16, u16)> = None;
    loop {
        let wait = if options.still { HEARTBEAT } else { FRAME };
        match requests.recv_timeout(wait) {
            Ok(Request::Show(id)) => {
                if let Some(index) = displays.iter().position(|d| d.id == id)
                    && index != current
                {
                    current = index;
                    println!("fake_mac: shows display {id}");
                    mac.update(&[layout(displays, &displays[current])])?;
                }
                continue;
            }
            Ok(Request::Picture) => {
                let display = &displays[current];
                let whole = Area {
                    x: 0,
                    y: 0,
                    width: display.width,
                    height: display.height,
                };
                let mut rects = mac.picture(display, whole);
                let (x, y) = pointer.unwrap_or((display.width / 2, display.height / 2));
                rects.push(cursor_position(x, y));
                mac.update(&rects)?;
                continue;
            }
            Ok(Request::Pointer(x, y)) => {
                pointer = Some((x, y));
                mac.update(&[cursor_position(x, y)])?;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => {}
        }
        if beat.elapsed() >= HEARTBEAT {
            mac.heartbeat()?;
            beat = Instant::now();
        }
        if options.blink {
            let hide = started.elapsed().as_secs() % 6 >= 4;
            if hide != hidden {
                hidden = hide;
                mac.status(if hide { 11 } else { 12 })?;
            }
        }
        if options.still {
            continue;
        }
        frame += 1;
        let display = &mut displays[current];
        let changed = display.animate(frame);
        let mut rects = mac.picture(display, changed);
        if pointer.is_none() {
            let angle = frame as f64 / 150.0 * TAU;
            let x = f64::from(display.width) * (0.5 + 0.3 * angle.cos());
            let y = f64::from(display.height) * (0.5 + 0.3 * angle.sin());
            rects.push(cursor_position(x as u16, y as u16));
        }
        mac.update(&rects)?;
    }
}

struct Recording {
    width: u16,
    height: u16,
    entries: Vec<(Duration, Vec<u8>)>,
}

// screenctl's format: a magic, the size, then microseconds, a length and a decrypted message each.
fn read_recording(path: &PathBuf) -> io::Result<Recording> {
    let bytes = fs::read(path)?;
    if bytes.len() < 12 || &bytes[..8] != b"CUERFB\x00\x01" {
        return Err(io::Error::other("not a recording of screenctl stream"));
    }
    let width = u16::from_be_bytes([bytes[8], bytes[9]]);
    let height = u16::from_be_bytes([bytes[10], bytes[11]]);
    let mut entries = Vec::new();
    let mut rest = &bytes[12..];
    while rest.len() >= 12 {
        let micros = u64::from_be_bytes(rest[..8].try_into().expect("8 bytes"));
        let len = support::be32(&rest[8..]) as usize;
        if rest.len() < 12 + len {
            break;
        }
        entries.push((Duration::from_micros(micros), rest[12..12 + len].to_vec()));
        rest = &rest[12 + len..];
    }
    println!(
        "fake_mac: replays {} messages of a {width}×{height} recording",
        entries.len()
    );
    Ok(Recording {
        width,
        height,
        entries,
    })
}

// The Mac's messages at the pace they came, whatever the client asks; then only the heartbeat.
fn replay(mac: &mut Writer, recording: &Recording, requests: &Receiver<Request>) -> io::Result<()> {
    let started = Instant::now();
    for (at, message) in &recording.entries {
        while let Some(wait) = at
            .checked_sub(started.elapsed())
            .filter(|wait| !wait.is_zero())
        {
            if let Err(RecvTimeoutError::Disconnected) = requests.recv_timeout(wait) {
                return Ok(());
            }
        }
        mac.send(message)?;
    }
    println!("fake_mac: the recording is over; only the heartbeat follows");
    loop {
        match requests.recv_timeout(HEARTBEAT) {
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => mac.heartbeat()?,
        }
    }
}
