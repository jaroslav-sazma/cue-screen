use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use zeroize::Zeroizing;

use crate::Error;
use crate::encoding;
use crate::framebuffer::{BYTES_PER_PIXEL, Framebuffer, Rect};
use crate::metadata::{
    DeviceInfo, DisplayInfo, KeyboardSource, Layout, MiscStatus, parse_vendor_keysyms,
};
use crate::mvs::{Area, Canvas, MvsDecoder};
use crate::pasteboard::PasteboardReply;
use crate::splitter::{MessageKind, ServerMessage};
use crate::wire::{be_u16, be_u32};
use crate::zlib::{self, Inflater};

const MAX_CURSOR_EDGE: u16 = 256;
const MAX_CACHED_CURSORS: usize = 256;

// A pointer shape in points, with straight alpha: blue, green, red, alpha.
#[derive(Clone, PartialEq, Eq)]
pub struct CursorShape {
    pub id: u32,
    pub width: u16,
    pub height: u16,
    pub hotspot: (u16, u16),
    pub bgra: Vec<u8>,
}

impl std::fmt::Debug for CursorShape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CursorShape")
            .field("id", &self.id)
            .field("size", &(self.width, self.height))
            .field("hotspot", &self.hotspot)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CursorUpdate {
    Shape(Arc<CursorShape>),
    // A select of a shape never stored: the pointer keeps the shape it has.
    Unknown { id: u32 },
    // A shape that did not inflate; each is a stream of its own, so nothing else is lost.
    Unreadable { id: u32 },
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ServerEvent {
    UpdateBegin,
    // The update is complete: a client re-arms here after a layout, not in its middle.
    UpdateEnd,
    Rectangle { rect: Rect, encoding: i32 },
    Resized { width: u16, height: u16 },
    Layout(Layout),
    DisplayInfo(DisplayInfo),
    Cursor(CursorUpdate),
    CursorPosition { x: u16, y: u16 },
    KeyboardSource(KeyboardSource),
    VendorKeysyms(Vec<u32>),
    DeviceInfo(DeviceInfo),
    // Metadata whose framing held but whose content did not read as documented.
    Unparsed { encoding: i32 },
    QuantizationTables,
    ZlibStreamRestarted,
    Bell,
    // Latin-1, standard RFB; Apple's pasteboard travels as Pasteboard.
    ServerCutText(Zeroizing<Vec<u8>>),
    MiscStatus(MiscStatus),
    Pasteboard(PasteboardReply),
    Drag { len: u32 },
    UserRequest,
    ColourMap,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DecodeStats {
    pub updates: u64,
    pub rectangles: u64,
    pub pixels: u64,
    pub compressed_bytes: u64,
    pub tiles: u64,
    pub dct_blocks: u64,
}

// Applies the Mac's messages, in order, to a framebuffer the caller owns: the thread that decodes
// holds the decoder and lends it the framebuffer, which the renderer takes dirty rectangles from.
// An error leaves the decoder failed, since the streams it follows cannot be resumed.
pub struct Decoder {
    zlib: Inflater,
    layout_seen: bool,
    mvs: Option<Box<MvsDecoder>>,
    cursors: HashMap<u32, Arc<CursorShape>>,
    cursor_order: VecDeque<u32>,
    scratch: Vec<u8>,
    events: VecDeque<ServerEvent>,
    stats: DecodeStats,
    failed: bool,
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Decoder {
    pub fn new() -> Self {
        Self {
            zlib: Inflater::new(),
            layout_seen: false,
            mvs: None,
            cursors: HashMap::new(),
            cursor_order: VecDeque::new(),
            scratch: Vec::new(),
            events: VecDeque::new(),
            stats: DecodeStats::default(),
            failed: false,
        }
    }

    pub fn apply(
        &mut self,
        message: &ServerMessage,
        framebuffer: &mut Framebuffer,
    ) -> Result<(), Error> {
        if self.failed {
            return Err(Error::Failed);
        }
        self.apply_message(message, framebuffer)
            .inspect_err(|_| self.failed = true)
    }

    pub fn poll_event(&mut self) -> Option<ServerEvent> {
        self.events.pop_front()
    }

    pub fn stats(&self) -> DecodeStats {
        self.stats
    }

    pub fn is_failed(&self) -> bool {
        self.failed
    }

    fn apply_message(
        &mut self,
        message: &ServerMessage,
        fb: &mut Framebuffer,
    ) -> Result<(), Error> {
        let bytes = message.bytes();
        match message.kind() {
            MessageKind::UpdateBegin { .. } => self.events.push_back(ServerEvent::UpdateBegin),
            MessageKind::UpdateEnd => {
                self.stats.updates += 1;
                self.events.push_back(ServerEvent::UpdateEnd);
            }
            MessageKind::Rectangle { rect, encoding } => {
                self.rectangle(rect, encoding, message.payload(), fb)?;
            }
            MessageKind::Bell => self.events.push_back(ServerEvent::Bell),
            MessageKind::ServerCutText => {
                self.events
                    .push_back(ServerEvent::ServerCutText(Zeroizing::new(
                        bytes[8..].to_vec(),
                    )))
            }
            MessageKind::MiscStatus => {
                if let Some(code) = bytes.get(6..8) {
                    let status = MiscStatus::from_code(be_u16(code));
                    self.events.push_back(ServerEvent::MiscStatus(status));
                }
            }
            MessageKind::Pasteboard => {
                let reply = PasteboardReply::parse(bytes)?;
                self.events.push_back(ServerEvent::Pasteboard(reply));
            }
            MessageKind::Drag => self.events.push_back(ServerEvent::Drag {
                len: be_u32(&bytes[12..]),
            }),
            MessageKind::UserRequest => self.events.push_back(ServerEvent::UserRequest),
            MessageKind::ColourMap => self.events.push_back(ServerEvent::ColourMap),
        }
        Ok(())
    }

    fn rectangle(
        &mut self,
        rect: Rect,
        encoding: i32,
        payload: &[u8],
        fb: &mut Framebuffer,
    ) -> Result<(), Error> {
        match encoding {
            encoding::RAW | encoding::ZLIB | encoding::ADAPTIVE_TILES => {
                self.pixels(rect, encoding, payload, fb)?;
            }
            encoding::ZRLE => {
                return Err(Error::protocol(
                    "the Mac sent ZRLE, which this client lists as Apple's viewer does but does \
                     not decode",
                ));
            }
            encoding::CURSOR => self.cursor(rect, payload),
            encoding::CURSOR_POSITION => self.events.push_back(ServerEvent::CursorPosition {
                x: rect.x,
                y: rect.y,
            }),
            encoding::DISPLAY_LAYOUT => {
                let layout = Layout::parse(&payload[2..])?;
                self.layout_seen = true;
                self.resize(fb, layout.framebuffer.0, layout.framebuffer.1)?;
                self.events.push_back(ServerEvent::Layout(layout));
            }
            // The layout is authoritative; a Mac sends DesktopSize only to a viewer that does
            // not list it.
            encoding::DESKTOP_SIZE if !self.layout_seen => {
                self.resize(fb, rect.width, rect.height)?;
            }
            encoding::DESKTOP_SIZE => {}
            encoding::LAST_RECT => {}
            encoding::DISPLAY_INFO => {
                let event = DisplayInfo::parse(payload).map(ServerEvent::DisplayInfo);
                self.metadata(encoding, event);
            }
            encoding::KEYBOARD_SOURCE => {
                let event = KeyboardSource::parse(&payload[2..]).map(ServerEvent::KeyboardSource);
                self.metadata(encoding, event);
            }
            encoding::VENDOR_KEYSYMS => {
                let event = parse_vendor_keysyms(&payload[2..]).map(ServerEvent::VendorKeysyms);
                self.metadata(encoding, event);
            }
            encoding::DEVICE_INFO => {
                let event = DeviceInfo::parse(&payload[2..]).map(ServerEvent::DeviceInfo);
                self.metadata(encoding, event);
            }
            other => {
                return Err(Error::protocol(format!(
                    "a rectangle in encoding {other}, which the decoder does not take"
                )));
            }
        }
        Ok(())
    }

    fn metadata(&mut self, encoding: i32, event: Result<ServerEvent, Error>) {
        self.events
            .push_back(event.unwrap_or(ServerEvent::Unparsed { encoding }));
    }

    fn resize(&mut self, fb: &mut Framebuffer, width: u16, height: u16) -> Result<(), Error> {
        if fb.resize(width, height)? {
            self.events
                .push_back(ServerEvent::Resized { width, height });
        }
        Ok(())
    }

    fn pixels(
        &mut self,
        rect: Rect,
        encoding: i32,
        payload: &[u8],
        fb: &mut Framebuffer,
    ) -> Result<(), Error> {
        let tables = encoding == encoding::ADAPTIVE_TILES && payload.get(4) == Some(&2);
        if !tables && (rect.is_empty() || !rect.fits_in(fb.width(), fb.height())) {
            return Err(Error::protocol(format!(
                "a rectangle {}×{} at {},{} on a {}×{} framebuffer",
                rect.width,
                rect.height,
                rect.x,
                rect.y,
                fb.width(),
                fb.height()
            )));
        }
        match encoding {
            encoding::RAW => fb.blit(rect, payload),
            encoding::ZLIB => {
                self.zlib_rectangle(rect, &payload[4..], fb)?;
            }
            _ => {
                let mvs = self.mvs.get_or_insert_with(|| {
                    Box::new(MvsDecoder::new(
                        usize::from(fb.width()),
                        usize::from(fb.height()),
                    ))
                });
                let area = Area {
                    x: usize::from(rect.x),
                    y: usize::from(rect.y),
                    w: usize::from(rect.width),
                    h: usize::from(rect.height),
                };
                let (width, height) = (usize::from(fb.width()), usize::from(fb.height()));
                let mut canvas = Canvas {
                    pixels: fb.pixels_mut(),
                    width,
                    height,
                };
                match mvs.apply(&payload[4..], area, &mut canvas)? {
                    None => {
                        self.events.push_back(ServerEvent::QuantizationTables);
                        return Ok(());
                    }
                    Some(stats) => {
                        self.stats.tiles += stats.tiles as u64;
                        self.stats.dct_blocks += stats.dct_blocks as u64;
                    }
                }
            }
        }
        if encoding != encoding::RAW {
            self.stats.compressed_bytes += payload.len() as u64 - 4;
        }
        self.stats.rectangles += 1;
        self.stats.pixels += rect.area();
        fb.mark_dirty(rect);
        self.events
            .push_back(ServerEvent::Rectangle { rect, encoding });
        Ok(())
    }

    // Whether the Mac starts a new deflate stream when the quality changes back to Full is not
    // known. A chunk that continues a stream after a sync flush opens with a block header, whose
    // first byte never has the low nibble 8 of a zlib header's CMF: that takes a stored block's
    // type, whose padding bits zlib writes as zero. A chunk that reads as a zlib header is tried
    // on a fresh stream, and the old stream is kept if that fails, which also neutralises a header
    // that only looks like one.
    fn zlib_rectangle(
        &mut self,
        rect: Rect,
        chunk: &[u8],
        fb: &mut Framebuffer,
    ) -> Result<(), Error> {
        if self.zlib.is_used() && zlib::starts_a_stream(chunk) {
            let mut fresh = Inflater::new();
            if inflate_into(&mut fresh, chunk, rect, fb, &mut self.scratch).is_ok() {
                self.zlib = fresh;
                self.events.push_back(ServerEvent::ZlibStreamRestarted);
                return Ok(());
            }
        }
        inflate_into(&mut self.zlib, chunk, rect, fb, &mut self.scratch)
    }

    fn cursor(&mut self, rect: Rect, payload: &[u8]) {
        let id = be_u32(payload);
        let data = &payload[8..];
        let update = if data.is_empty() {
            match self.cursors.get(&id) {
                Some(shape) => CursorUpdate::Shape(Arc::clone(shape)),
                None => CursorUpdate::Unknown { id },
            }
        } else {
            match self.store_cursor(id, rect, data) {
                Some(shape) => CursorUpdate::Shape(shape),
                None => CursorUpdate::Unreadable { id },
            }
        };
        self.events.push_back(ServerEvent::Cursor(update));
    }

    // A pixmap of blue, green, red and an unused byte, then a separate alpha plane.
    fn store_cursor(&mut self, id: u32, rect: Rect, data: &[u8]) -> Option<Arc<CursorShape>> {
        if rect.is_empty() || rect.width > MAX_CURSOR_EDGE || rect.height > MAX_CURSOR_EDGE {
            return None;
        }
        let pixels = rect.area() as usize;
        let raw = zlib::inflate_independent(data, pixels * 5, "a cursor").ok()?;
        let (colour, alpha) = raw.split_at(pixels * BYTES_PER_PIXEL);
        let mut bgra = Vec::with_capacity(pixels * BYTES_PER_PIXEL);
        for (pixel, &a) in colour.as_chunks::<BYTES_PER_PIXEL>().0.iter().zip(alpha) {
            bgra.extend_from_slice(&[pixel[0], pixel[1], pixel[2], a]);
        }
        let shape = Arc::new(CursorShape {
            id,
            width: rect.width,
            height: rect.height,
            hotspot: (rect.x, rect.y),
            bgra,
        });
        if self.cursors.insert(id, Arc::clone(&shape)).is_none() {
            self.cursor_order.push_back(id);
            if self.cursor_order.len() > MAX_CACHED_CURSORS
                && let Some(oldest) = self.cursor_order.pop_front()
            {
                self.cursors.remove(&oldest);
            }
        }
        Some(shape)
    }
}

// Straight into the framebuffer's rows when the rectangle spans its width, else through scratch.
fn inflate_into(
    inflater: &mut Inflater,
    chunk: &[u8],
    rect: Rect,
    fb: &mut Framebuffer,
    scratch: &mut Vec<u8>,
) -> Result<(), Error> {
    const WHAT: &str = "a zlib rectangle";
    if rect.x == 0 && rect.width == fb.width() {
        return inflater.inflate_exact(chunk, fb.rows_mut(rect), WHAT);
    }
    scratch.resize(rect.area() as usize * BYTES_PER_PIXEL, 0);
    inflater.inflate_exact(chunk, scratch, WHAT)?;
    fb.blit(rect, scratch);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::tests::{layout_payload, two_displays};
    use crate::mvs::tests::FullBody;
    use crate::splitter::MessageSplitter;
    use crate::splitter::tests::rect_bytes;
    use crate::zlib::tests::Deflater;

    // The Mac's side of a stream: updates of rectangles, and messages between them.
    struct Mac {
        bytes: Vec<u8>,
        zlib: Deflater,
    }

    impl Mac {
        fn new() -> Self {
            Self {
                bytes: Vec::new(),
                zlib: Deflater::new(1),
            }
        }

        fn update(&mut self, rects: &[Vec<u8>]) {
            self.bytes.extend_from_slice(&[0, 0]);
            self.bytes
                .extend_from_slice(&(rects.len() as u16).to_be_bytes());
            for rect in rects {
                self.bytes.extend_from_slice(rect);
            }
        }

        fn zlib_rect(&mut self, rect: Rect, pixels: &[u8]) -> Vec<u8> {
            let chunk = self.zlib.chunk(pixels);
            prefixed(rect, encoding::ZLIB, &chunk)
        }
    }

    fn prefixed(rect: Rect, encoding: i32, body: &[u8]) -> Vec<u8> {
        let mut payload = (body.len() as u32).to_be_bytes().to_vec();
        payload.extend_from_slice(body);
        rect_bytes(rect, encoding, &payload)
    }

    fn pattern(rect: Rect, seed: u8) -> Vec<u8> {
        (0..rect.area() as usize * 4)
            .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed) ^ (i / 97) as u8)
            .collect()
    }

    fn layout_rect(framebuffer: (u16, u16), current: Option<u32>) -> Vec<u8> {
        rect_bytes(
            Rect::default(),
            encoding::DISPLAY_LAYOUT,
            &layout_payload(framebuffer, current, &two_displays()),
        )
    }

    fn cursor_rect(id: u32, rect: Rect, deflated: &[u8]) -> Vec<u8> {
        let mut payload = id.to_be_bytes().to_vec();
        payload.extend_from_slice(&(deflated.len() as u32).to_be_bytes());
        payload.extend_from_slice(deflated);
        rect_bytes(rect, encoding::CURSOR, &payload)
    }

    struct Outcome {
        pixels: Vec<u8>,
        size: (u16, u16),
        events: Vec<ServerEvent>,
        stats: DecodeStats,
    }

    fn run(stream: &[u8], step: usize) -> Result<Outcome, Error> {
        let mut splitter = MessageSplitter::new();
        let mut decoder = Decoder::new();
        let mut fb = Framebuffer::new(64, 32)?;
        let mut events = Vec::new();
        let mut buffer = Vec::new();
        for piece in stream.chunks(step.max(1)) {
            buffer.extend_from_slice(piece);
            while let Some((message, used)) = splitter.next(&buffer)? {
                buffer.drain(..used);
                decoder.apply(&message, &mut fb)?;
                events.extend(std::iter::from_fn(|| decoder.poll_event()));
            }
        }
        Ok(Outcome {
            pixels: fb.pixels().to_vec(),
            size: (fb.width(), fb.height()),
            events,
            stats: decoder.stats(),
        })
    }

    fn sample() -> (Vec<u8>, Vec<u8>) {
        let mut mac = Mac::new();
        let mut expected = vec![0u8; 80 * 40 * 4];
        let mut paint = |rect: Rect, pixels: &[u8]| {
            for row in 0..usize::from(rect.height) {
                let src = row * usize::from(rect.width) * 4;
                let dst = ((usize::from(rect.y) + row) * 80 + usize::from(rect.x)) * 4;
                expected[dst..dst + usize::from(rect.width) * 4]
                    .copy_from_slice(&pixels[src..src + usize::from(rect.width) * 4]);
            }
        };
        let layout = layout_rect((80, 40), Some(1));
        mac.update(&[layout]);
        let full = Rect::new(0, 0, 80, 16);
        let part = Rect::new(5, 20, 30, 7);
        let raw = Rect::new(70, 35, 3, 2);
        let (a, b, c) = (pattern(full, 1), pattern(part, 2), pattern(raw, 3));
        paint(full, &a);
        paint(part, &b);
        paint(raw, &c);
        let za = mac.zlib_rect(full, &a);
        let zb = mac.zlib_rect(part, &b);
        mac.update(&[za, rect_bytes(raw, encoding::RAW, &c)]);
        mac.bytes.extend_from_slice(&[0x14, 0, 0, 4, 0, 1, 0, 4]);
        mac.update(&[zb]);
        let again = pattern(part, 9);
        paint(part, &again);
        let zc = mac.zlib_rect(part, &again);
        mac.bytes.extend_from_slice(&[0, 0, 0xff, 0xff]);
        mac.bytes.extend(zc);
        mac.bytes.extend(rect_bytes(
            Rect::new(3, 4, 0, 0),
            encoding::CURSOR_POSITION,
            &[],
        ));
        mac.bytes
            .extend(rect_bytes(Rect::default(), encoding::LAST_RECT, &[]));
        mac.bytes.push(0x02);
        (mac.bytes, expected)
    }

    #[test]
    fn paints_raw_and_one_zlib_stream_across_rectangles() {
        let (stream, expected) = sample();
        let outcome = run(&stream, stream.len()).unwrap();
        assert_eq!(outcome.size, (80, 40));
        assert_eq!(outcome.pixels, expected);
        assert_eq!(outcome.stats.updates, 4);
        assert_eq!(outcome.stats.rectangles, 4);
        assert!(matches!(
            outcome.events[1],
            ServerEvent::Resized {
                width: 80,
                height: 40
            }
        ));
        assert!(matches!(&outcome.events[2], ServerEvent::Layout(l) if l.current == Some(1)));
        assert!(
            outcome
                .events
                .contains(&ServerEvent::MiscStatus(MiscStatus::Heartbeat))
        );
        assert!(
            outcome
                .events
                .contains(&ServerEvent::CursorPosition { x: 3, y: 4 })
        );
        assert_eq!(outcome.events.last(), Some(&ServerEvent::Bell));
        let ends = outcome
            .events
            .iter()
            .filter(|e| **e == ServerEvent::UpdateEnd)
            .count();
        assert_eq!(ends, 4);
    }

    #[test]
    fn any_split_paints_the_same() {
        let (stream, expected) = sample();
        let whole = run(&stream, stream.len()).unwrap();
        for step in [1, 3, 17, 4096] {
            let split = run(&stream, step).unwrap();
            assert_eq!(split.pixels, expected, "step {step}");
            assert_eq!(split.events, whole.events, "step {step}");
        }
    }

    #[test]
    fn marks_what_it_painted_dirty() {
        let mut mac = Mac::new();
        let rect = Rect::new(8, 8, 16, 8);
        let pixels = pattern(rect, 5);
        let zlib = mac.zlib_rect(rect, &pixels);
        mac.update(&[zlib]);
        let mut splitter = MessageSplitter::new();
        let mut decoder = Decoder::new();
        let mut fb = Framebuffer::new(64, 32).unwrap();
        fb.take_dirty();
        let mut input = mac.bytes.as_slice();
        while let Some((message, used)) = splitter.next(input).unwrap() {
            input = &input[used..];
            decoder.apply(&message, &mut fb).unwrap();
        }
        assert_eq!(fb.take_dirty().rects(), &[rect]);
    }

    #[test]
    fn stores_and_selects_cursor_shapes() {
        let (w, h) = (3u16, 2u16);
        let mut raw = Vec::new();
        for i in 0..6u8 {
            raw.extend_from_slice(&[i, 10 + i, 20 + i, 0xee]);
        }
        raw.extend_from_slice(&[0, 50, 100, 150, 200, 255]);
        let deflated = Deflater::new(9).chunk(&raw);
        let mut mac = Mac::new();
        mac.update(&[
            cursor_rect(1000, Rect::new(1, 2, w, h), &deflated),
            cursor_rect(1000, Rect::default(), &[]),
            cursor_rect(1001, Rect::default(), &[]),
            cursor_rect(1002, Rect::new(0, 0, 2, 2), &deflated),
        ]);
        let outcome = run(&mac.bytes, 5).unwrap();
        let cursors: Vec<&CursorUpdate> = outcome
            .events
            .iter()
            .filter_map(|e| match e {
                ServerEvent::Cursor(c) => Some(c),
                _ => None,
            })
            .collect();
        let CursorUpdate::Shape(shape) = cursors[0] else {
            panic!("{:?}", cursors[0]);
        };
        assert_eq!((shape.width, shape.height, shape.hotspot), (3, 2, (1, 2)));
        assert_eq!(&shape.bgra[..8], &[0, 10, 20, 0, 1, 11, 21, 50]);
        assert_eq!(shape.bgra[23], 255);
        assert_eq!(cursors[1], &CursorUpdate::Shape(Arc::clone(shape)));
        assert_eq!(cursors[2], &CursorUpdate::Unknown { id: 1001 });
        assert_eq!(cursors[3], &CursorUpdate::Unreadable { id: 1002 });
    }

    #[test]
    fn reads_metadata_and_server_messages() {
        let mut mac = Mac::new();
        let mut source = vec![0x00, 0x1f, 0x00, 0x01, 0, 0, 0, 0, 0x00, 0x17];
        source.extend_from_slice(b"com.apple.keylayout.ABC");
        let keysyms = [0, 12, 0, 1, 0, 2, 0x10, 8, 0xfd, 0, 0x10, 8, 0xfd, 1];
        let mut device = vec![0, 22, 0, 2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 4, 0, 1, 0, 1];
        device.extend_from_slice(b"Mac\0\0\0");
        mac.update(&[
            rect_bytes(Rect::default(), encoding::KEYBOARD_SOURCE, &source),
            rect_bytes(Rect::default(), encoding::VENDOR_KEYSYMS, &keysyms),
            rect_bytes(Rect::default(), encoding::DEVICE_INFO, &device),
            rect_bytes(Rect::default(), encoding::DEVICE_INFO, &[0, 1, 9]),
            rect_bytes(Rect::new(0, 0, 100, 50), encoding::DESKTOP_SIZE, &[]),
        ]);
        mac.bytes
            .extend_from_slice(&[0x03, 0, 0, 0, 0, 0, 0, 2, b'h', b'i']);
        mac.bytes.extend_from_slice(&[0x14, 0, 0, 4, 0, 1, 0, 17]);
        mac.bytes
            .extend(crate::pasteboard::send(&[crate::pasteboard::Item::text("x")], false).unwrap());
        let events = run(&mac.bytes, 7).unwrap().events;
        let source = events.iter().find_map(|e| match e {
            ServerEvent::KeyboardSource(source) => Some(source),
            _ => None,
        });
        let source = source.unwrap();
        assert_eq!(source.id, "com.apple.keylayout.ABC");
        assert!(!source.secure_input);
        assert!(events.contains(&ServerEvent::VendorKeysyms(vec![0x1008fd00, 0x1008fd01])));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ServerEvent::DeviceInfo(d) if d.model == "Mac"))
        );
        assert!(events.contains(&ServerEvent::Unparsed {
            encoding: encoding::DEVICE_INFO
        }));
        assert!(events.contains(&ServerEvent::Resized {
            width: 100,
            height: 50
        }));
        assert!(events.contains(&ServerEvent::ServerCutText(Zeroizing::new(b"hi".to_vec()))));
        assert!(events.contains(&ServerEvent::MiscStatus(MiscStatus::UserSessionChanged)));
        let reply = events.iter().find_map(|e| match e {
            ServerEvent::Pasteboard(reply) => Some(reply.clone()),
            _ => None,
        });
        assert_eq!(
            reply.unwrap().items().unwrap(),
            vec![crate::pasteboard::Item::text("x")]
        );
    }

    #[test]
    fn follows_a_quality_switch_whether_or_not_the_mac_restarts_its_stream() {
        for restart in [false, true] {
            let mut mac = Mac::new();
            let rect = Rect::new(0, 0, 64, 32);
            let first = pattern(rect, 1);
            let z = mac.zlib_rect(rect, &first);
            mac.update(&[z]);
            let mut tables = vec![2u8];
            tables.extend([16u8; 128]);
            let mut tiles = FullBody::new();
            tiles.run(0, 4);
            mac.update(&[
                prefixed(Rect::default(), encoding::ADAPTIVE_TILES, &tables),
                prefixed(
                    Rect::new(0, 0, 16, 16),
                    encoding::ADAPTIVE_TILES,
                    &tiles.body(3, 5),
                ),
            ]);
            if restart {
                mac.zlib = Deflater::new(1);
            }
            let second = pattern(rect, 2);
            let z = mac.zlib_rect(rect, &second);
            mac.update(&[z]);
            let outcome = run(&mac.bytes, 11).unwrap();
            assert_eq!(outcome.pixels, second, "restart {restart}");
            assert_eq!(
                outcome.events.contains(&ServerEvent::ZlibStreamRestarted),
                restart
            );
            assert!(outcome.events.contains(&ServerEvent::QuantizationTables));
            assert_eq!(outcome.stats.tiles, 4);
        }
    }

    #[test]
    fn refuses_what_does_not_fit_and_stays_failed() {
        let mut mac = Mac::new();
        mac.update(&[rect_bytes(Rect::new(60, 0, 8, 1), encoding::RAW, &[0; 32])]);
        assert!(run(&mac.bytes, 64).is_err());
        let mut mac = Mac::new();
        let rect = Rect::new(0, 0, 4, 4);
        let good = mac.zlib_rect(rect, &pattern(rect, 0));
        let mut garbled = good.clone();
        garbled[16] ^= 0xff;
        mac.update(&[good, garbled]);
        let mut splitter = MessageSplitter::new();
        let mut decoder = Decoder::new();
        let mut fb = Framebuffer::new(64, 32).unwrap();
        let mut input = mac.bytes.as_slice();
        let mut failure = None;
        while let Some((message, used)) = splitter.next(input).unwrap() {
            input = &input[used..];
            if let Err(error) = decoder.apply(&message, &mut fb) {
                failure.get_or_insert(error);
            }
        }
        assert!(failure.is_some());
        assert!(decoder.is_failed());
        let (message, _) = MessageSplitter::new().next(&[2]).unwrap().unwrap();
        assert!(matches!(
            decoder.apply(&message, &mut fb),
            Err(Error::Failed)
        ));
    }

    // One splitter, decoder and framebuffer across rounds, so that the zlib stream, the cursor
    // cache, the Adaptive state and the size carry over; only a failure starts them afresh, as a
    // failed decoder stays failed.
    #[test]
    fn mutated_streams_never_panic() {
        let (stream, _) = sample();
        let mut cursor = Mac::new();
        cursor.update(&[cursor_rect(
            7,
            Rect::new(0, 0, 2, 2),
            &Deflater::new(9).chunk(&[1; 20]),
        )]);
        let mut tiles = FullBody::new();
        tiles.dct(Some(3));
        tiles.solid(9, 9, 9);
        tiles.bare(1);
        tiles.bare(2);
        let mut tables = vec![2u8];
        tables.extend([16u8; 128]);
        let mut adaptive = Mac::new();
        adaptive.update(&[
            prefixed(Rect::default(), encoding::ADAPTIVE_TILES, &tables),
            prefixed(
                Rect::new(1, 1, 30, 9),
                encoding::ADAPTIVE_TILES,
                &tiles.body(15, 25),
            ),
        ]);
        let mut metadata = Mac::new();
        let mut source = vec![0x00, 0x1f, 0x00, 0x01, 0, 0, 0, 1, 0x00, 0x17];
        source.extend_from_slice(b"com.apple.keylayout.ABC");
        let mut device = vec![0, 22, 0, 2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 4, 0, 1, 0, 1];
        device.extend_from_slice(b"Mac\0\0\0");
        let mut display_info = vec![0, 80, 0, 40, 0, 0, 0, 0, 0, 1];
        display_info.extend([3; 0x1c]);
        metadata.update(&[
            layout_rect((48, 24), None),
            rect_bytes(Rect::default(), encoding::KEYBOARD_SOURCE, &source),
            rect_bytes(
                Rect::default(),
                encoding::VENDOR_KEYSYMS,
                &[0, 8, 0, 1, 0, 1, 0x10, 8, 0xfd, 0],
            ),
            rect_bytes(Rect::default(), encoding::DEVICE_INFO, &device),
            rect_bytes(Rect::default(), encoding::DISPLAY_INFO, &display_info),
            rect_bytes(Rect::new(0, 0, 40, 20), encoding::DESKTOP_SIZE, &[]),
        ]);
        let mut messages = vec![0x03, 0, 0, 0, 0, 0, 0, 5];
        messages.extend_from_slice(b"hello");
        messages.extend_from_slice(&[0x14, 0, 0, 4, 0, 1, 0, 2]);
        messages.extend(
            crate::pasteboard::send(&[crate::pasteboard::Item::text("copied")], false).unwrap(),
        );
        messages.extend_from_slice(&[0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 2, 7, 7]);
        messages.extend_from_slice(&[0x23, 0, 0, 16]);
        messages.extend_from_slice(&[5; 16]);
        messages.extend_from_slice(&[0x01, 0, 0, 0, 0, 1, 1, 2, 3, 4, 5, 6]);
        let corpus = [
            stream,
            cursor.bytes,
            adaptive.bytes,
            metadata.bytes,
            messages,
        ];
        let mut state = 7u64;
        let mut next = |bound: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((state >> 33) as usize) % bound.max(1)
        };
        let fresh = || {
            (
                MessageSplitter::new(),
                Decoder::new(),
                Framebuffer::new(64, 32).unwrap(),
            )
        };
        let (mut splitter, mut decoder, mut fb) = fresh();
        let mut kinds = std::collections::HashSet::new();
        for round in 0..4000 {
            let mut bytes = corpus[round % corpus.len()].clone();
            match next(5) {
                0 => {
                    for _ in 0..1 + next(3) {
                        let at = next(bytes.len());
                        bytes[at] ^= 1 << next(8);
                    }
                }
                1 => bytes.truncate(next(bytes.len())),
                2 => {
                    let at = next(bytes.len().saturating_sub(4));
                    let value = [0u32, 1, 0xff, 0xffff, 0x7fff_ffff, u32::MAX][next(6)];
                    let width = [1, 2, 4][next(3)].min(bytes.len() - at);
                    bytes[at..at + width].copy_from_slice(&value.to_be_bytes()[4 - width..]);
                }
                3 => {
                    let at = next(bytes.len());
                    bytes.insert(at, next(256) as u8);
                }
                _ => {}
            }
            let mut buffer = Vec::new();
            let mut failed = false;
            'feed: for piece in bytes.chunks(1 + next(64)) {
                buffer.extend_from_slice(piece);
                loop {
                    match splitter.next(&buffer) {
                        Ok(Some((message, used))) => {
                            buffer.drain(..used);
                            if decoder.apply(&message, &mut fb).is_err() {
                                failed = true;
                                break 'feed;
                            }
                            while let Some(event) = decoder.poll_event() {
                                kinds.insert(std::mem::discriminant(&event));
                            }
                        }
                        Ok(None) => break,
                        Err(_) => {
                            failed = true;
                            break 'feed;
                        }
                    }
                }
            }
            if failed {
                (splitter, decoder, fb) = fresh();
            } else if !buffer.is_empty() {
                splitter = MessageSplitter::new();
            }
        }
        assert!(kinds.len() > 15, "{} kinds of event", kinds.len());
    }
}
