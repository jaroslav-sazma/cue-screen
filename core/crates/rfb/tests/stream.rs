mod support;

use cue_rfb::client::{
    self, Buttons, PUSH_PAUSED, SET_PIXEL_FORMAT_BGRX, auto_framebuffer_update,
    framebuffer_update_request,
};
use cue_rfb::{
    Decoder, DisplayChoice, Encodings, Error, Framebuffer, MessageSplitter, MiscStatus, Quality,
    Rect, ServerEvent, SessionReader, SessionWriter, StreamConfig, StreamDriver,
};
use flate2::{Compress, Compression, FlushCompress};
use support::{MacRecords, establish};

// The client of the threading model, run in one thread: the reader's decrypting and splitting,
// the decoder, the driver and the writer.
struct Client {
    reader: SessionReader,
    writer: SessionWriter,
    splitter: MessageSplitter,
    decoder: Decoder,
    driver: StreamDriver,
    framebuffer: Framebuffer,
    events: Vec<ServerEvent>,
}

impl Client {
    fn new(config: StreamConfig) -> (Self, Mac) {
        let (session, _) = establish(21);
        let (reader, writer) = session.split();
        let client = Self {
            reader,
            writer,
            splitter: MessageSplitter::new(),
            decoder: Decoder::new(),
            driver: StreamDriver::new(config),
            framebuffer: Framebuffer::new(2940, 1846).unwrap(),
            events: Vec::new(),
        };
        (client, Mac::new())
    }

    fn receive(&mut self, wire: &[u8], step: usize) -> Result<(), Error> {
        for piece in wire.chunks(step) {
            self.reader.decrypt(piece)?;
            while let Some(message) = self.splitter.next_from(&mut self.reader)? {
                self.decoder.apply(&message, &mut self.framebuffer)?;
                while let Some(event) = self.decoder.poll_event() {
                    self.driver.handle(&event);
                    self.events.push(event);
                }
            }
        }
        Ok(())
    }

    fn send(&mut self) -> Vec<u8> {
        let mut wire = Vec::new();
        while let Some(message) = self.driver.poll_message() {
            self.writer
                .encrypt_message_into(&message.bytes, &mut wire)
                .unwrap();
        }
        wire
    }
}

// The Mac after the rekey: its two record directions and its deflate stream.
struct Mac {
    out: MacRecords,
    inbound: MacRecords,
    zlib: Compress,
}

impl Mac {
    fn new() -> Self {
        Self {
            out: MacRecords::new(),
            inbound: MacRecords::new(),
            zlib: Compress::new(Compression::new(1), true),
        }
    }

    fn update(&mut self, rects: &[Vec<u8>]) -> Vec<u8> {
        let mut message = vec![0, 0];
        message.extend_from_slice(&(rects.len() as u16).to_be_bytes());
        for rect in rects {
            message.extend_from_slice(rect);
        }
        self.out.seal(&message)
    }

    fn zlib_rect(&mut self, rect: Rect, pixels: &[u8]) -> Vec<u8> {
        let mut chunk = Vec::with_capacity(pixels.len() + 1024);
        let start = self.zlib.total_in();
        while ((self.zlib.total_in() - start) as usize) < pixels.len()
            || chunk.len() == chunk.capacity()
        {
            chunk.reserve(1024);
            let done = (self.zlib.total_in() - start) as usize;
            self.zlib
                .compress_vec(&pixels[done..], &mut chunk, FlushCompress::Sync)
                .unwrap();
        }
        let mut payload = (chunk.len() as u32).to_be_bytes().to_vec();
        payload.extend_from_slice(&chunk);
        rect_bytes(rect, 6, &payload)
    }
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
    let mut body = Vec::new();
    for v in [5, width / 2, height / 2, width, height] {
        body.extend_from_slice(&v.to_be_bytes());
    }
    body.extend_from_slice(&u32::MAX.to_be_bytes());
    body.extend_from_slice(&flags.to_be_bytes());
    body.extend_from_slice(&1u16.to_be_bytes());
    body.extend_from_slice(&2.0f64.to_be_bytes());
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

fn messages(mac: &mut Mac, wire: &[u8]) -> Vec<Vec<u8>> {
    let mut plain = mac.inbound.open(wire);
    let mut out = Vec::new();
    while !plain.is_empty() {
        let len = match plain[0] {
            0x00 => 20,
            0x02 => 4 + 4 * u16::from_be_bytes([plain[2], plain[3]]) as usize,
            0x03 => 10,
            0x09 => 16,
            0x0d => 8,
            0x10 => 18,
            0x15 => 8,
            other => panic!("unexpected message {other:#04x}"),
        };
        out.push(plain.drain(..len).collect());
    }
    out
}

#[test]
fn a_session_streams_the_macs_picture_as_measured() {
    let (mut client, mut mac) = Client::new(StreamConfig::default());
    let opening = client.send();
    assert_eq!(
        messages(&mut mac, &opening),
        [
            SET_PIXEL_FORMAT_BGRX.to_vec(),
            Encodings::standard(Quality::Full).message()
        ]
    );

    let (width, height) = (1280u16, 720u16);
    let fb = Rect::new(0, 0, width, height);
    let wire = mac.update(&[layout(width, height, 0x4)]);
    client.receive(&wire, 7).unwrap();
    assert_eq!(
        (client.framebuffer.width(), client.framebuffer.height()),
        (width, height)
    );
    assert_eq!(
        messages(&mut mac, &client.send()),
        [
            SET_PIXEL_FORMAT_BGRX.to_vec(),
            auto_framebuffer_update(0, fb).to_vec(),
            framebuffer_update_request(false, fb).to_vec(),
        ]
    );

    let mut expected = vec![0u8; usize::from(width) * usize::from(height) * 4];
    let mut paint = |rect: Rect, pixels: &[u8]| {
        let row = usize::from(rect.width) * 4;
        for (y, line) in pixels.chunks_exact(row).enumerate() {
            let at = ((usize::from(rect.y) + y) * usize::from(width) + usize::from(rect.x)) * 4;
            expected[at..at + row].copy_from_slice(line);
        }
    };
    let mut wire = Vec::new();
    let mut rects = Vec::new();
    for strip in 0..(height / 64 + 1) {
        let top = strip * 64;
        let rect = Rect::new(0, top, width, 64.min(height - top));
        let pixels = pattern(rect, u32::from(strip));
        paint(rect, &pixels);
        rects.push(mac.zlib_rect(rect, &pixels));
    }
    wire.extend(mac.update(&rects));
    wire.extend(mac.out.seal(&[0x14, 0, 0, 4, 0, 1, 0, 4]));
    let small = Rect::new(100, 200, 37, 21);
    let pixels = pattern(small, 99);
    paint(small, &pixels);
    let rect = mac.zlib_rect(small, &pixels);
    wire.extend(mac.update(&[rect]));
    client.receive(&wire, 4093).unwrap();
    assert_eq!(client.framebuffer.pixels(), expected.as_slice());
    assert!(
        client
            .events
            .contains(&ServerEvent::MiscStatus(MiscStatus::Heartbeat))
    );
    assert!(
        client.send().is_empty(),
        "nothing is sent after a pushed update"
    );
    let dirty = client.framebuffer.take_dirty();
    assert_eq!(dirty.bounds(), Some(fb));

    let (width, height) = (1920u16, 1080u16);
    client
        .receive(&mac.update(&[layout(width, height, 0x5)]), 1)
        .unwrap();
    let fb = Rect::new(0, 0, width, height);
    assert_eq!(
        messages(&mut mac, &client.send()),
        [
            client::auto_pasteboard(true).to_vec(),
            auto_framebuffer_update(0, fb).to_vec(),
            framebuffer_update_request(false, fb).to_vec(),
        ]
    );

    client.driver.pause();
    client.driver.resume();
    assert_eq!(
        messages(&mut mac, &client.send()),
        [
            auto_framebuffer_update(PUSH_PAUSED, fb).to_vec(),
            auto_framebuffer_update(0, fb).to_vec(),
            framebuffer_update_request(false, fb).to_vec(),
        ]
    );

    let click = client::click_event(
        client.writer.input_cipher(),
        Buttons::LEFT,
        300,
        400,
        Some(2),
    );
    let wire = client.writer.encrypt_message(&click).unwrap();
    let sent = messages(&mut mac, &wire);
    assert_eq!(sent[0][..2], [0x10, 0x05]);
    let block = mac.inbound.decrypt_input_block(&sent[0][2..]);
    assert_eq!(block[10..], [0xff, 0x01, 0x01, 0x2c, 0x01, 0x90]);
}

#[test]
fn an_unrequested_rekey_ends_the_stream() {
    let (mut client, mut mac) = Client::new(StreamConfig {
        quality: Quality::Adaptive,
        display: DisplayChoice::All,
    });
    let opening = messages(&mut mac, &client.send());
    assert_eq!(opening[1], Encodings::standard(Quality::Adaptive).message());
    assert_eq!(
        opening[2],
        client::set_display(client::DisplaySelection::All).to_vec()
    );
    let wire = mac.update(&[rect_bytes(Rect::default(), 0x44f, &[0; 36])]);
    assert!(matches!(
        client.receive(&wire, 5),
        Err(Error::UnrequestedRekey)
    ));
    assert!(client.reader.is_failed());
    assert!(matches!(
        client.writer.encrypt_message(&[2]),
        Err(Error::Failed)
    ));
}
