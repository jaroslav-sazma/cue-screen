use std::fs::{OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use cue_rfb::{
    Backlog, CursorUpdate, Decoder, Framebuffer, Layout, MAX_BACKLOG_BYTES, MessageSplitter,
    MiscStatus, Pacer, Pacing, Quality, Rect, ServerEvent, ServerMessage, SessionReader,
    SessionWriter, StreamConfig, StreamDriver,
};

use crate::args::StreamOptions;
use crate::login::{self, Failure};
use crate::png;
use crate::recording::Recorder;

const TICK: Duration = Duration::from_millis(100);
const LAYOUT_WAIT: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Counters {
    wire: AtomicU64,
    queued: AtomicU64,
    queued_bytes: AtomicU64,
    // Set by the reader, read before the queue: the queue is what is 2 GiB long.
    overrun: AtomicBool,
}

enum Arrival {
    Message(ServerMessage, Instant),
    Closed,
    Failed(Failure),
}

pub fn run(options: &StreamOptions) -> Result<(), Failure> {
    if let Some(path) = &options.record {
        Recorder::check(path).map_err(|e| Failure::Io("could not create the recording", e))?;
    }
    let logged_in = login::log_in(&options.login)?;
    let mut recorder = match &options.record {
        Some(path) => Some(
            Recorder::create(path).map_err(|e| Failure::Io("could not create the recording", e))?,
        ),
        None => None,
    };
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        // A second Ctrl-C ends the process at once; the socket still closes with a reset.
        signal_hook::flag::register_conditional_shutdown(signal, 130, Arc::clone(&stop))
            .and_then(|_| signal_hook::flag::register(signal, Arc::clone(&stop)))
            .map_err(|e| Failure::Io("could not handle Ctrl-C", e))?;
    }
    let init = logged_in.server_init;
    let stream = logged_in.connection.stream;
    if let Some(recorder) = &mut recorder {
        recorder
            .begin(init.width, init.height)
            .map_err(|e| Failure::Io("could not write the recording", e))?;
    }
    let framebuffer = Framebuffer::new(init.width, init.height)?;
    let (reader, writer) = logged_in.session.split();
    let counters = Arc::new(Counters::default());
    let (sender, receiver) = mpsc::channel();
    let read_stream = stream
        .try_clone()
        .and_then(|clone| clone.set_read_timeout(None).map(|()| clone))
        .map_err(|e| Failure::Io("could not share the connection", e))?;
    let reader_thread = {
        let counters = Arc::clone(&counters);
        thread::Builder::new()
            .name("reader".into())
            .spawn(move || read(read_stream, reader, recorder, &counters, &sender))
            .map_err(|e| Failure::Io("could not start the reader", e))?
    };
    let mut session = Streaming::new(options, stream, writer, framebuffer);
    let outcome = session
        .flush()
        .and_then(|()| session.run(&receiver, &stop, &counters, (init.width, init.height)));
    drop(receiver);
    session.close();
    let _ = reader_thread.join();
    drop(session.stream.take());
    println!("Closed the connection with a reset.");
    session.finish(options.screenshot.as_deref());
    outcome
}

// The reader thread: receive, decrypt and split, never decode, so that the Mac never waits to
// write; it reads no input while it writes an update. The login may have decrypted the Mac's
// first messages already, so they are split before the first read.
fn read(
    mut stream: TcpStream,
    mut reader: SessionReader,
    mut recorder: Option<Recorder>,
    counters: &Counters,
    sender: &Sender<Arrival>,
) {
    let start = Instant::now();
    let mut splitter = MessageSplitter::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut at = start;
    let outcome = loop {
        loop {
            match splitter.next_from(&mut reader) {
                Ok(Some(message)) => {
                    if let Some(file) = &mut recorder
                        && let Err(e) = file.write(at - start, &message)
                    {
                        eprintln!("screenctl: the recording stopped: {e}");
                        recorder = None;
                    }
                    counters.queued.fetch_add(1, Ordering::Relaxed);
                    let queued = counters
                        .queued_bytes
                        .fetch_add(message.len() as u64, Ordering::Relaxed);
                    if queued > MAX_BACKLOG_BYTES {
                        counters.overrun.store(true, Ordering::Release);
                        return finish_recording(recorder);
                    }
                    if sender.send(Arrival::Message(message, at)).is_err() {
                        return finish_recording(recorder);
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    finish_recording(recorder);
                    let _ = sender.send(Arrival::Failed(error.into()));
                    return;
                }
            }
        }
        let read = match stream.read(&mut buffer) {
            Ok(0) => break Arrival::Closed,
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => break Arrival::Failed(Failure::Io("could not receive", e)),
        };
        at = Instant::now();
        counters.wire.fetch_add(read as u64, Ordering::Relaxed);
        if let Err(error) = reader.decrypt(&buffer[..read]) {
            break Arrival::Failed(error.into());
        }
    };
    finish_recording(recorder);
    let _ = sender.send(outcome);
}

fn finish_recording(recorder: Option<Recorder>) {
    if let Some(recorder) = recorder
        && let Err(e) = recorder.finish()
    {
        eprintln!("screenctl: the recording could not be completed: {e}");
    }
}

struct Second {
    updates: u64,
    rectangles: u64,
    pixels: u64,
    decode: Vec<Duration>,
    waits: Vec<Duration>,
}

impl Second {
    fn new() -> Self {
        Self {
            updates: 0,
            rectangles: 0,
            pixels: 0,
            decode: Vec::new(),
            waits: Vec::new(),
        }
    }
}

struct Streaming {
    // Its linger is zero: dropped, it closes the connection with a reset.
    stream: Option<TcpStream>,
    writer: SessionWriter,
    driver: StreamDriver,
    decoder: Decoder,
    framebuffer: Framebuffer,
    seconds: Option<Duration>,
    switch_quality: Option<Duration>,
    start: Instant,
    second: Second,
    all_decode: Vec<Duration>,
    last_heartbeat: Option<Instant>,
    pacer: Pacer,
    waiting_since: Option<Instant>,
    keyboard_source: Option<String>,
    cursor_updates: u64,
    wire_seen: u64,
}

impl Streaming {
    fn new(
        options: &StreamOptions,
        stream: TcpStream,
        writer: SessionWriter,
        framebuffer: Framebuffer,
    ) -> Self {
        let config = StreamConfig {
            quality: options.quality,
            display: options.display,
        };
        Self {
            stream: Some(stream),
            writer,
            driver: StreamDriver::new(config),
            decoder: Decoder::new(),
            framebuffer,
            seconds: options.seconds.map(Duration::from_secs),
            switch_quality: options.switch_quality.map(Duration::from_secs),
            start: Instant::now(),
            second: Second::new(),
            all_decode: Vec::new(),
            last_heartbeat: None,
            pacer: Pacer::new(),
            waiting_since: None,
            keyboard_source: None,
            cursor_updates: 0,
            wire_seen: 0,
        }
    }

    fn flush(&mut self) -> Result<(), Failure> {
        let mut wire = Vec::new();
        while let Some(message) = self.driver.poll_message() {
            println!("→ {}", message.label);
            if message.label.starts_with("SetDisplay") {
                self.waiting_since = Some(Instant::now());
            }
            self.writer
                .encrypt_message_into(&message.bytes, &mut wire)?;
        }
        if let Some(stream) = &mut self.stream
            && !wire.is_empty()
        {
            stream
                .write_all(&wire)
                .map_err(|e| Failure::Io("could not send", e))?;
        }
        Ok(())
    }

    // Ends the reader's blocking read; the reset follows once the reader has let go.
    fn close(&self) {
        if let Some(stream) = &self.stream {
            let _ = stream.shutdown(Shutdown::Read);
        }
    }

    fn run(
        &mut self,
        receiver: &Receiver<Arrival>,
        stop: &AtomicBool,
        counters: &Counters,
        server_init: (u16, u16),
    ) -> Result<(), Failure> {
        let mut next_report = self.start + Duration::from_secs(1);
        let mut next_switch = self.switch_quality.map(|every| self.start + every);
        loop {
            if stop.load(Ordering::Relaxed) {
                println!("Stopping on Ctrl-C.");
                return Ok(());
            }
            if self.seconds.is_some_and(|s| self.start.elapsed() >= s) {
                return Ok(());
            }
            if counters.overrun.load(Ordering::Acquire) {
                let error = io::Error::other("the decoder fell more than 2 GiB behind");
                return Err(Failure::Io("stopped", error));
            }
            match receiver.recv_timeout(TICK) {
                Ok(Arrival::Message(message, at)) => {
                    counters.queued.fetch_sub(1, Ordering::Relaxed);
                    let len = message.len() as u64;
                    let queued = counters.queued_bytes.fetch_sub(len, Ordering::Relaxed) - len;
                    self.decode(&message, at, queued)?;
                }
                Ok(Arrival::Closed) => {
                    println!("The Mac closed the connection.");
                    return Ok(());
                }
                Ok(Arrival::Failed(failure)) => return Err(failure),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
            self.give_up_waiting(server_init);
            if let (Some(at), Some(every)) = (next_switch, self.switch_quality)
                && Instant::now() >= at
            {
                let quality = match self.driver.quality() {
                    Quality::Full => Quality::Adaptive,
                    Quality::Adaptive => Quality::Full,
                };
                println!("Switching to {quality:?} quality.");
                self.driver.set_quality(quality);
                next_switch = Some(at + every);
            }
            self.flush()?;
            let now = Instant::now();
            if now >= next_report {
                self.report(counters);
                next_report += Duration::from_secs(1);
            }
        }
    }

    fn give_up_waiting(&mut self, server_init: (u16, u16)) {
        if !self.driver.awaiting_layout() {
            self.waiting_since = None;
            return;
        }
        let since = *self.waiting_since.get_or_insert_with(Instant::now);
        if since.elapsed() < LAYOUT_WAIT {
            return;
        }
        match self.driver.layout() {
            Some(_) => println!(
                "No layout named the selected display within {} s: arming what the Mac sends.",
                LAYOUT_WAIT.as_secs()
            ),
            None => println!(
                "No layout within {} s: arming over ServerInit's {}×{}.",
                LAYOUT_WAIT.as_secs(),
                server_init.0,
                server_init.1
            ),
        }
        self.driver.arm_without_layout(server_init.0, server_init.1);
        self.waiting_since = None;
    }

    fn decode(
        &mut self,
        message: &ServerMessage,
        arrived: Instant,
        queued: u64,
    ) -> Result<(), Failure> {
        let started = Instant::now();
        let wait = started - arrived;
        self.decoder.apply(message, &mut self.framebuffer)?;
        let took = started.elapsed();
        self.second.decode.push(took);
        self.second.waits.push(wait);
        self.all_decode.push(took);
        self.pace(Backlog {
            wait,
            bytes: queued,
        });
        while let Some(event) = self.decoder.poll_event() {
            self.driver.handle(&event);
            self.print(&event, arrived);
        }
        Ok(())
    }

    // The Mac reads no input while it writes, so a decoder that falls behind slows it down.
    fn pace(&mut self, backlog: Backlog) {
        let current = self.driver.pacing();
        let pacing = self.pacer.observe(backlog, Instant::now());
        if pacing == current {
            return;
        }
        match pacing {
            Pacing::Draining => println!(
                "Decoding is {} ms and {:.1} MB behind: the Mac stops pushing until it catches up.",
                backlog.wait.as_millis(),
                backlog.bytes as f64 / 1e6
            ),
            _ if current == Pacing::Draining => {
                println!("Caught up: asking the Mac for the whole picture again.");
            }
            Pacing::Immediate => println!("Caught up: the Mac pushes every change again."),
            _ if pacing < current => println!(
                "Catching up: pacing the Mac at {} µs.",
                pacing.interval_us()
            ),
            _ => println!(
                "Decoding is {} ms behind: pacing the Mac at {} µs.",
                backlog.wait.as_millis(),
                pacing.interval_us()
            ),
        }
        self.driver.set_pacing(pacing);
    }

    fn print(&mut self, event: &ServerEvent, arrived: Instant) {
        let t = arrived.duration_since(self.start).as_secs_f64();
        match event {
            ServerEvent::UpdateEnd => self.second.updates += 1,
            ServerEvent::Rectangle { rect, .. } => {
                self.second.rectangles += 1;
                self.second.pixels += rect.area();
            }
            ServerEvent::Layout(layout) => print_layout(t, layout),
            ServerEvent::Resized { width, height } => {
                println!("[{t:7.3}] Framebuffer {width}×{height}.");
            }
            ServerEvent::Cursor(update) => {
                self.cursor_updates += 1;
                if self.cursor_updates > 20 {
                    return;
                }
                match update {
                    CursorUpdate::Shape(shape) => println!(
                        "[{t:7.3}] Cursor {}: {}×{} points, hotspot {},{}.",
                        shape.id, shape.width, shape.height, shape.hotspot.0, shape.hotspot.1
                    ),
                    other => println!("[{t:7.3}] Cursor: {other:?}."),
                }
                if self.cursor_updates == 20 {
                    println!("          (further cursor changes are only counted)");
                }
            }
            ServerEvent::CursorPosition { x, y } => {
                println!("[{t:7.3}] The Mac moved the pointer to {x},{y}.");
            }
            ServerEvent::MiscStatus(status) => {
                let since = self
                    .last_heartbeat
                    .map(|last| format!(", {:.2} s after the last", (arrived - last).as_secs_f64()))
                    .unwrap_or_default();
                if *status == MiscStatus::Heartbeat {
                    self.last_heartbeat = Some(arrived);
                    println!("[{t:7.3}] MiscStatus 4, heartbeat{since}.");
                } else {
                    println!("[{t:7.3}] MiscStatus {} ({status:?}).", status.code());
                }
            }
            ServerEvent::KeyboardSource(source) => {
                if self.keyboard_source.as_deref() != Some(source.id.as_str()) {
                    println!(
                        "[{t:7.3}] Keyboard source {}{}.",
                        source.id,
                        if source.secure_input {
                            ", secure input"
                        } else {
                            ""
                        }
                    );
                    self.keyboard_source = Some(source.id.clone());
                }
            }
            ServerEvent::VendorKeysyms(keysyms) => {
                let list: Vec<String> = keysyms.iter().map(|k| format!("{k:#010x}")).collect();
                println!("[{t:7.3}] Vendor keysyms {}.", list.join(", "));
            }
            ServerEvent::DeviceInfo(info) => println!("[{t:7.3}] Device: {info:?}."),
            ServerEvent::DisplayInfo(info) => {
                println!(
                    "[{t:7.3}] DisplayInfo: {}×{}, {} displays.",
                    info.width,
                    info.height,
                    info.records.len()
                );
            }
            ServerEvent::Unparsed { encoding } => {
                println!(
                    "[{t:7.3}] A rectangle in encoding {encoding:#x} did not read as documented."
                );
            }
            ServerEvent::QuantizationTables => println!("[{t:7.3}] Adaptive quantization tables."),
            ServerEvent::ZlibStreamRestarted => {
                println!("[{t:7.3}] The Mac started a new zlib stream.");
            }
            ServerEvent::ServerCutText(text) => {
                println!("[{t:7.3}] Cut text of {} bytes.", text.len());
            }
            ServerEvent::Pasteboard(reply) => {
                println!("[{t:7.3}] Pasteboard: {} bytes.", reply.uncompressed_len);
            }
            ServerEvent::UpdateBegin => {}
            other => println!("[{t:7.3}] {other:?}."),
        }
    }

    fn report(&mut self, counters: &Counters) {
        let second = std::mem::replace(&mut self.second, Second::new());
        let wire = counters.wire.load(Ordering::Relaxed);
        let megabytes = (wire - self.wire_seen) as f64 / 1e6;
        self.wire_seen = wire;
        let mut decode = second.decode;
        let mut waits = second.waits;
        println!(
            "[{:7.3}] {} updates/s, {} rectangles/s, {megabytes:.2} MB/s on the wire, {:.1} \
             Mpx/s; decode p50 {} p99 {}; reader backlog {} messages, {:.1} kB, waited p50 {} \
             p99 {}",
            self.start.elapsed().as_secs_f64(),
            second.updates,
            second.rectangles,
            second.pixels as f64 / 1e6,
            millis(percentile(&mut decode, 50)),
            millis(percentile(&mut decode, 99)),
            counters.queued.load(Ordering::Relaxed),
            counters.queued_bytes.load(Ordering::Relaxed) as f64 / 1e3,
            millis(percentile(&mut waits, 50)),
            millis(percentile(&mut waits, 99)),
        );
    }

    fn finish(&mut self, screenshot: Option<&Path>) {
        let elapsed = self.start.elapsed().as_secs_f64();
        let stats = self.decoder.stats();
        let mut decode = std::mem::take(&mut self.all_decode);
        let busy: Duration = decode.iter().sum();
        println!("Summary over {elapsed:.1} s:");
        println!(
            "  {} updates ({:.1}/s), {} rectangles, {:.1} Mpx decoded ({:.1} Mpx/s), {:.2} MB \
             compressed",
            stats.updates,
            stats.updates as f64 / elapsed,
            stats.rectangles,
            stats.pixels as f64 / 1e6,
            stats.pixels as f64 / 1e6 / elapsed,
            stats.compressed_bytes as f64 / 1e6,
        );
        if stats.tiles > 0 {
            println!(
                "  {} Adaptive tiles, {} of them DCT-coded",
                stats.tiles, stats.dct_blocks
            );
        }
        println!(
            "  decoding: {:.1} ms busy in total, per message p50 {} p99 {} max {}",
            busy.as_secs_f64() * 1e3,
            millis(percentile(&mut decode, 50)),
            millis(percentile(&mut decode, 99)),
            millis(decode.last().copied()),
        );
        println!("  {} cursor changes", self.cursor_updates);
        if let Some(path) = screenshot {
            self.screenshots(path);
        }
    }

    fn screenshots(&self, path: &Path) {
        let regions = match self.driver.layout() {
            Some(layout) => layout.regions(),
            None => Vec::new(),
        };
        let regions = if regions.is_empty() {
            vec![(0, self.framebuffer.bounds())]
        } else {
            regions
        };
        for (id, rect) in &regions {
            let file = if regions.len() == 1 {
                path.to_path_buf()
            } else {
                numbered(path, *id)
            };
            match write_png(&self.framebuffer, *rect, &file) {
                Ok(()) => println!(
                    "Wrote {} ({}×{} pixels).",
                    file.display(),
                    rect.width,
                    rect.height
                ),
                Err(e) => eprintln!("screenctl: could not write {}: {e}", file.display()),
            }
        }
    }
}

fn print_layout(t: f64, layout: &Layout) {
    let current = match layout.current {
        Some(id) => format!("display {id}"),
        None => "all displays".to_owned(),
    };
    println!(
        "[{t:7.3}] Layout: framebuffer {}×{} showing {current}, desktop {}×{} points, flags \
         {:#x}{}.",
        layout.framebuffer.0,
        layout.framebuffer.1,
        layout.desktop_points.0,
        layout.desktop_points.1,
        layout.flags.0,
        if layout.flags.on_console() {
            " (on console)"
        } else {
            ""
        }
    );
    if layout.skipped_displays > 0 {
        println!(
            "          {} display records without a size or with an impossible density left out",
            layout.skipped_displays
        );
    }
    for display in &layout.displays {
        println!(
            "          display {}{}: {}×{} points, {}×{} pixels at {},{}, density {}, server \
             scale {}{}",
            display.id,
            if display.flags.main() { " (main)" } else { "" },
            display.points.width(),
            display.points.height(),
            display.pixels.width(),
            display.pixels.height(),
            display.pixels.left,
            display.pixels.top,
            display.density,
            display.server_scale,
            if display.flags.mirrored() {
                ", mirrored"
            } else {
                ""
            },
        );
    }
}

fn numbered(path: &Path, id: u32) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_else(|| "png".to_owned());
    path.with_file_name(format!("{stem}-{id}.{extension}"))
}

fn write_png(framebuffer: &Framebuffer, rect: Rect, path: &Path) -> io::Result<()> {
    if !rect.fits_in(framebuffer.width(), framebuffer.height()) {
        return Err(io::Error::other("the display lies outside the framebuffer"));
    }
    let left = usize::from(rect.x) * 4;
    let right = left + usize::from(rect.width) * 4;
    let rows = (rect.y..rect.y + rect.height).map(|y| &framebuffer.row(y)[left..right]);
    let png = png::encode_bgrx(u32::from(rect.width), u32::from(rect.height), rows);
    // Only its owner may read the picture, also when the file was there already.
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(Permissions::from_mode(0o600))?;
    file.set_len(0)?;
    file.write_all(&png)
}

fn percentile(values: &mut [Duration], p: usize) -> Option<Duration> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[(values.len() - 1) * p / 100])
}

fn millis(value: Option<Duration>) -> String {
    match value {
        Some(d) => format!("{:.2} ms", d.as_secs_f64() * 1e3),
        None => "–".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::tests::temp_path;

    #[test]
    fn a_screenshot_is_only_its_owners_to_read() {
        let framebuffer = Framebuffer::new(4, 2).unwrap();
        let path = temp_path("shot.png");
        std::fs::write(&path, vec![7; 10_000]).unwrap();
        std::fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();
        write_png(&framebuffer, Rect::new(0, 0, 4, 2), &path).unwrap();
        let metadata = std::fs::metadata(&path).unwrap();
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        let png = std::fs::read(&path).unwrap();
        assert_eq!(&png[1..4], b"PNG");
        assert!(png.len() < 10_000, "the old contents are gone");
        std::fs::remove_file(&path).unwrap();
        write_png(&framebuffer, Rect::new(0, 0, 4, 2), &path).unwrap();
        let metadata = std::fs::metadata(&path).unwrap();
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        std::fs::remove_file(&path).unwrap();
        assert!(write_png(&framebuffer, Rect::new(0, 0, 5, 2), &path).is_err());
    }
}
