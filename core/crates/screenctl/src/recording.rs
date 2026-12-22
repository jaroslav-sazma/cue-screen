use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Duration;

use cue_rfb::{MessageKind, ServerMessage};

// A recording is this magic, ServerInit's width and height as big-endian u16s, then one entry
// per message the Mac sent after the prelude: a big-endian u64 of microseconds since the
// recording started, a u32 length and the decrypted message. The contents of the pasteboard,
// cut text, drags and user requests are zeroed; the picture is not.
pub const MAGIC: [u8; 8] = *b"CUERFB\x00\x01";
const MAX_ENTRY: usize = 128 << 20;

pub struct Recorder {
    file: BufWriter<File>,
}

impl Recorder {
    // Before the login, so that a name already taken fails before the password is asked for,
    // and a login cut short leaves no empty file behind.
    pub fn check(path: &Path) -> io::Result<()> {
        if std::fs::symlink_metadata(path).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "the file exists already",
            ));
        }
        match path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            Some(parent) if !parent.is_dir() => Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the folder does not exist",
            )),
            _ => Ok(()),
        }
    }

    // Never replaces a file, and only its owner may read what it holds.
    pub fn create(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        Ok(Self {
            file: BufWriter::with_capacity(1 << 20, file),
        })
    }

    pub fn begin(&mut self, width: u16, height: u16) -> io::Result<()> {
        self.file.write_all(&MAGIC)?;
        self.file.write_all(&width.to_be_bytes())?;
        self.file.write_all(&height.to_be_bytes())
    }

    // Flushed at the end of each update and after each message outside one, so that a process
    // that is killed loses little.
    pub fn write(&mut self, at: Duration, message: &ServerMessage) -> io::Result<()> {
        match message.kind() {
            MessageKind::UpdateEnd => return self.file.flush(),
            _ if message.is_empty() => return Ok(()),
            _ => {}
        }
        let redacted;
        let message = match message.kind() {
            MessageKind::Pasteboard
            | MessageKind::ServerCutText
            | MessageKind::Drag
            | MessageKind::UserRequest => {
                let mut copy = message.clone();
                copy.redact();
                redacted = copy;
                &redacted
            }
            _ => message,
        };
        let micros = u64::try_from(at.as_micros()).unwrap_or(u64::MAX);
        self.file.write_all(&micros.to_be_bytes())?;
        self.file.write_all(&(message.len() as u32).to_be_bytes())?;
        self.file.write_all(message.bytes())?;
        match message.kind() {
            MessageKind::UpdateBegin { .. } | MessageKind::Rectangle { .. } => Ok(()),
            _ => self.file.flush(),
        }
    }

    pub fn finish(mut self) -> io::Result<()> {
        self.file.flush()
    }
}

pub struct Recording {
    pub width: u16,
    pub height: u16,
    pub entries: Vec<(Duration, Vec<u8>)>,
    // The bytes of a last entry cut short, by a process that was killed or a disk that was full.
    pub truncated: usize,
}

impl Recording {
    pub fn read(path: &Path) -> io::Result<Self> {
        let mut bytes = Vec::new();
        File::open(path)?.read_to_end(&mut bytes)?;
        Self::parse(&bytes)
    }

    pub fn parse(bytes: &[u8]) -> io::Result<Self> {
        let invalid = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_owned());
        if bytes.len() < 12 || bytes[..8] != MAGIC {
            return Err(invalid("not a recording of screenctl stream"));
        }
        let width = u16::from_be_bytes([bytes[8], bytes[9]]);
        let height = u16::from_be_bytes([bytes[10], bytes[11]]);
        let mut entries = Vec::new();
        let mut rest = &bytes[12..];
        while rest.len() >= 12 {
            let micros = u64::from_be_bytes(rest[..8].try_into().expect("8 bytes"));
            let len = u32::from_be_bytes(rest[8..12].try_into().expect("4 bytes")) as usize;
            if len > MAX_ENTRY {
                return Err(invalid(
                    "an entry of the recording is longer than any message",
                ));
            }
            if rest.len() < 12 + len {
                break;
            }
            entries.push((Duration::from_micros(micros), rest[12..12 + len].to_vec()));
            rest = &rest[12 + len..];
        }
        Ok(Self {
            width,
            height,
            entries,
            truncated: rest.len(),
        })
    }
}

#[cfg(test)]
pub mod tests {
    use cue_rfb::MessageSplitter;
    use flate2::{Compress, Compression, FlushCompress};

    use super::*;

    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as u32
        }
    }

    // A desktop as a screen looks: a menu bar, a sidebar, a window of text on white and a photo.
    struct Screen {
        width: usize,
        pixels: Vec<u8>,
        rng: Lcg,
    }

    impl Screen {
        fn new(width: usize, height: usize) -> Self {
            let mut screen = Self {
                width,
                pixels: vec![0; width * height * 4],
                rng: Lcg(5),
            };
            for y in 0..height {
                for x in 0..width {
                    let (b, g, r) = if y < 50 {
                        (236, 236, 236)
                    } else if x > width * 2 / 3 && y > height / 2 {
                        let n = (screen.rng.next() & 31) as u8;
                        let base = ((x / 7 + y / 5) % 200) as u8;
                        (base.saturating_add(n), base / 2 + n, 255 - base)
                    } else if x < width / 10 {
                        let v = (180 + y * 60 / height) as u8;
                        (v, v, v)
                    } else {
                        (255, 255, 255)
                    };
                    let at = (y * width + x) * 4;
                    screen.pixels[at..at + 4].copy_from_slice(&[b, g, r, 0]);
                }
            }
            let mut y = 80;
            while y + 18 < height / 2 {
                screen.text_line(width / 10 + 20, y, width / 2);
                y += 18;
            }
            screen
        }

        fn text_line(&mut self, left: usize, y: usize, len: usize) {
            let mut x = left;
            while x + 8 < (left + len).min(self.width) {
                self.glyph(x, y);
                x += 8 + if self.rng.next().is_multiple_of(6) {
                    6
                } else {
                    0
                };
            }
        }

        fn glyph(&mut self, x: usize, y: usize) {
            let glyph = self.rng.next();
            for gy in 0..12 {
                for gx in 0..7 {
                    let on = (glyph >> ((gy * 7 + gx) % 32)) & 1 == 1 && (gy + gx) % 3 != 0;
                    let v = if on {
                        [20u8, 60, 120, 200][(self.rng.next() & 3) as usize]
                    } else {
                        255
                    };
                    let at = ((y + gy) * self.width + x + gx) * 4;
                    self.pixels[at..at + 4].copy_from_slice(&[v, v, v, 0]);
                }
            }
        }

        fn scroll(&mut self, top: usize, bottom: usize, by: usize) {
            let stride = self.width * 4;
            self.pixels
                .copy_within((top + by) * stride..bottom * stride, top * stride);
            for y in (bottom - by..bottom).step_by(18) {
                if y + 12 < bottom {
                    self.text_line(self.width / 10 + 20, y, self.width / 2);
                }
            }
        }

        fn rect(&self, x: usize, y: usize, w: usize, h: usize) -> Vec<u8> {
            let mut out = Vec::with_capacity(w * h * 4);
            for row in y..y + h {
                let at = (row * self.width + x) * 4;
                out.extend_from_slice(&self.pixels[at..at + w * 4]);
            }
            out
        }
    }

    struct Writer {
        out: Vec<u8>,
        zlib: Compress,
    }

    impl Writer {
        fn entry(&mut self, at: Duration, bytes: &[u8]) {
            self.out
                .extend_from_slice(&(at.as_micros() as u64).to_be_bytes());
            self.out
                .extend_from_slice(&(bytes.len() as u32).to_be_bytes());
            self.out.extend_from_slice(bytes);
        }

        fn header(x: usize, y: usize, w: usize, h: usize, encoding: i32) -> Vec<u8> {
            let mut out = Vec::new();
            for v in [x, y, w, h] {
                out.extend_from_slice(&(v as u16).to_be_bytes());
            }
            out.extend_from_slice(&encoding.to_be_bytes());
            out
        }

        fn update(&mut self, at: Duration, rects: Vec<Vec<u8>>) {
            let mut head = vec![0, 0];
            head.extend_from_slice(&(rects.len() as u16).to_be_bytes());
            self.entry(at, &head);
            for rect in rects {
                self.entry(at, &rect);
            }
        }

        fn zlib(&mut self, screen: &Screen, x: usize, y: usize, w: usize, h: usize) -> Vec<u8> {
            let pixels = screen.rect(x, y, w, h);
            let mut chunk = Vec::with_capacity(pixels.len() + 1024);
            let start = self.zlib.total_in();
            loop {
                let done = (self.zlib.total_in() - start) as usize;
                chunk.reserve(1024);
                self.zlib
                    .compress_vec(&pixels[done..], &mut chunk, FlushCompress::Sync)
                    .unwrap();
                if (self.zlib.total_in() - start) as usize == pixels.len()
                    && chunk.len() < chunk.capacity()
                {
                    break;
                }
            }
            let mut rect = Self::header(x, y, w, h, 6);
            rect.extend_from_slice(&(chunk.len() as u32).to_be_bytes());
            rect.extend_from_slice(&chunk);
            rect
        }
    }

    fn layout(width: usize, height: usize) -> Vec<u8> {
        let (w, h) = (width as u16, height as u16);
        let mut body = Vec::new();
        for v in [5, w / 2, h / 2, w, h] {
            body.extend_from_slice(&v.to_be_bytes());
        }
        body.extend_from_slice(&u32::MAX.to_be_bytes());
        body.extend_from_slice(&5u32.to_be_bytes());
        body.extend_from_slice(&1u16.to_be_bytes());
        body.extend_from_slice(&2.0f64.to_be_bytes());
        body.extend_from_slice(&1.0f64.to_be_bytes());
        body.extend_from_slice(&1u32.to_be_bytes());
        for v in [0, 0, h / 2, w / 2, 0, 0, h, w] {
            body.extend_from_slice(&v.to_be_bytes());
        }
        body.extend_from_slice(&1u32.to_be_bytes());
        body.extend_from_slice(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
        let mut rect = Writer::header(0, 0, 0, 0, 0x451);
        rect.extend_from_slice(&(body.len() as u16).to_be_bytes());
        rect.extend_from_slice(&body);
        rect
    }

    // What a Mac might send in Full quality over `ticks` sixtieths of a second: the whole screen
    // in strips, then typing every tick and a scroll every fourth, with a heartbeat now and then.
    pub fn synthetic(width: usize, height: usize, ticks: u32) -> Vec<u8> {
        let mut screen = Screen::new(width, height);
        let mut writer = Writer {
            out: MAGIC.to_vec(),
            zlib: Compress::new(Compression::new(1), true),
        };
        writer.out.extend_from_slice(&(width as u16).to_be_bytes());
        writer.out.extend_from_slice(&(height as u16).to_be_bytes());
        writer.update(Duration::ZERO, vec![layout(width, height)]);
        let strips: Vec<Vec<u8>> = (0..height)
            .step_by(64)
            .map(|y| writer.zlib(&screen, 0, y, width, 64.min(height - y)))
            .collect();
        writer.update(Duration::from_millis(30), strips);
        let (mut caret_x, mut caret_y) = (width / 10 + 20, height / 2 - 40);
        for tick in 1..=ticks {
            let at = Duration::from_micros(30_000 + u64::from(tick) * 16_667);
            screen.glyph(caret_x, caret_y);
            let typed = writer.zlib(&screen, caret_x - 8, caret_y - 2, 24, 16);
            writer.update(at, vec![typed]);
            caret_x += 8;
            if caret_x + 16 > width / 2 {
                caret_x = width / 10 + 20;
                caret_y = if caret_y + 40 > height / 2 {
                    80
                } else {
                    caret_y + 18
                };
            }
            if tick % 4 == 0 {
                let (top, bottom) = (60, height / 2);
                screen.scroll(top, bottom, 36);
                let left = width / 10;
                let strips: Vec<Vec<u8>> = (top..bottom)
                    .step_by(64)
                    .map(|y| writer.zlib(&screen, left, y, width / 2, 64.min(bottom - y)))
                    .collect();
                writer.update(at + Duration::from_millis(2), strips);
            }
            if tick % 126 == 0 {
                writer.entry(at, &[0x14, 0, 0, 4, 0, 1, 0, 4]);
            }
        }
        writer.out
    }

    #[test]
    fn a_synthetic_recording_decodes() {
        let bytes = synthetic(320, 200, 40);
        let recording = Recording::parse(&bytes).unwrap();
        let mut splitter = MessageSplitter::new();
        let mut decoder = cue_rfb::Decoder::new();
        let mut fb = cue_rfb::Framebuffer::new(recording.width, recording.height).unwrap();
        let mut pending = Vec::new();
        for (_, entry) in &recording.entries {
            pending.extend_from_slice(entry);
            while let Some((message, used)) = splitter.next(&pending).unwrap() {
                pending.drain(..used);
                decoder.apply(&message, &mut fb).unwrap();
            }
        }
        assert!(pending.is_empty());
        assert_eq!(decoder.stats().updates, 2 + 40 + 10);
        assert!(fb.pixels().iter().any(|&b| b != 0));
    }

    // Writes a 30-second recording at 2940×1846 for benchmarking replay without a Mac:
    // CUE_SYNTHETIC_RECORDING=FILE cargo test --release -p screenctl -- --ignored synthetic
    #[test]
    #[ignore = "writes a file for benchmarks"]
    fn write_a_synthetic_recording() {
        let path = std::env::var_os("CUE_SYNTHETIC_RECORDING").expect("CUE_SYNTHETIC_RECORDING");
        std::fs::write(path, synthetic(2940, 1846, 1800)).unwrap();
    }

    pub fn temp_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("screenctl-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let _ = std::fs::remove_file(&path);
        path
    }

    fn split(stream: &[u8]) -> Vec<ServerMessage> {
        let mut splitter = MessageSplitter::new();
        let mut rest = stream;
        let mut out = Vec::new();
        while let Some((message, used)) = splitter.next(rest).unwrap() {
            rest = &rest[used..];
            out.push(message);
        }
        out
    }

    #[test]
    fn a_recording_reads_back_without_the_pasteboard() {
        let mut stream = vec![
            0x00, 0x00, 0x00, 0x01, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0x04, 0x4c,
        ];
        stream.extend_from_slice(&[
            0x1f, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 2, 0xab, 0xcd,
        ]);
        stream.extend_from_slice(&[0x02]);
        let path = temp_path("roundtrip.rec");
        let mut recorder = Recorder::create(&path).unwrap();
        recorder.begin(2940, 1846).unwrap();
        for (i, message) in split(&stream).iter().enumerate() {
            recorder
                .write(Duration::from_millis(i as u64), message)
                .unwrap();
        }
        recorder.finish().unwrap();
        assert!(Recorder::create(&path).is_err(), "never overwrites a file");
        let recording = Recording::read(&path).unwrap();
        assert_eq!((recording.width, recording.height), (2940, 1846));
        assert_eq!(recording.truncated, 0);
        let bytes: Vec<u8> = recording
            .entries
            .iter()
            .flat_map(|(_, b)| b.clone())
            .collect();
        assert_eq!(bytes.len(), stream.len());
        assert_eq!(&bytes[..32], &stream[..32]);
        assert_eq!(&bytes[32..34], &[0, 0]);
        assert_eq!(recording.entries[1].0, Duration::from_millis(1));
        let mode = std::fs::metadata(&path).unwrap();
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&mode.permissions()) & 0o777,
            0o600
        );
        let whole = std::fs::read(&path).unwrap();
        for cut in [1, 5, 12, 13] {
            let recording = Recording::parse(&whole[..whole.len() - cut]).unwrap();
            assert_eq!(recording.entries.len(), 3, "cut {cut}");
            assert_eq!(recording.truncated, 13 - cut, "cut {cut}");
        }
        std::fs::remove_file(&path).unwrap();
        assert!(Recording::parse(b"CUERFB\x00\x01\x00").is_err());
        assert!(Recording::parse(b"something else").is_err());
        let mut long = whole[..12].to_vec();
        long.extend_from_slice(&[0; 8]);
        long.extend_from_slice(&u32::MAX.to_be_bytes());
        assert!(Recording::parse(&long).is_err());
    }

    #[test]
    fn flushes_at_the_end_of_each_update() {
        let path = temp_path("flushed.rec");
        Recorder::check(&path).unwrap();
        let mut recorder = Recorder::create(&path).unwrap();
        assert!(Recorder::check(&path).is_err(), "a name that is taken");
        assert!(Recorder::check(&temp_path("none").join("x.rec")).is_err());
        recorder.begin(8, 8).unwrap();
        let stream = [0x00, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let messages = split(&stream);
        recorder.write(Duration::ZERO, &messages[0]).unwrap();
        recorder.write(Duration::ZERO, &messages[1]).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap().len(),
            0,
            "buffered inside an update"
        );
        recorder.write(Duration::ZERO, &messages[2]).unwrap();
        let written = std::fs::read(&path).unwrap();
        assert_eq!(written.len(), 12 + 12 + 4 + 12 + 12);
        assert_eq!(Recording::parse(&written).unwrap().entries.len(), 2);
        drop(recorder);
        std::fs::remove_file(&path).unwrap();
    }
}
