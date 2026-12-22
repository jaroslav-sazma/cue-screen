use zeroize::Zeroize;

use crate::encoding;
use crate::framebuffer::{BYTES_PER_PIXEL, MAX_FRAMEBUFFER_PIXELS, Rect};
use crate::metadata::{DISPLAY_INFO_HEAD, DISPLAY_INFO_RECORD};
use crate::pasteboard::MAX_ARCHIVE;
use crate::session::SessionReader;
use crate::wire::{be_u16, be_u32};
use crate::{Error, messages};

const RECT_HEADER: usize = 12;
// What zDesk documents as the most an Adaptive tile rectangle holds.
const MAX_ADAPTIVE_PAYLOAD: usize = 100_000_000;
const MAX_CURSOR_PAYLOAD: usize = 1 << 20;
const MAX_DISPLAY_INFO_RECORDS: usize = 64;
const MAX_CUT_TEXT: usize = 16 << 20;
const MAX_MISC_STATUS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageKind {
    UpdateBegin { rectangles: u16 },
    // `bytes` hold the 12-byte rectangle header, then its payload.
    Rectangle { rect: Rect, encoding: i32 },
    // After an update's last rectangle, or its LastRect; it has no bytes of its own.
    UpdateEnd,
    ColourMap,
    Bell,
    ServerCutText,
    MiscStatus,
    Pasteboard,
    Drag,
    UserRequest,
}

// One server message, or one rectangle of an update, with its bytes as they came: what the
// thread reading the socket hands to the decoding thread.
#[derive(Clone, PartialEq, Eq)]
pub struct ServerMessage {
    kind: MessageKind,
    bytes: Vec<u8>,
}

impl std::fmt::Debug for ServerMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerMessage")
            .field("kind", &self.kind)
            .field("len", &self.bytes.len())
            .finish()
    }
}

// What the pasteboard, cut text, a drag or a user request carried is overwritten with the copy,
// as the session's own plaintext is once taken.
impl Drop for ServerMessage {
    fn drop(&mut self) {
        if self.carries_content() {
            self.bytes.zeroize();
        }
    }
}

impl ServerMessage {
    fn carries_content(&self) -> bool {
        matches!(
            self.kind,
            MessageKind::Pasteboard
                | MessageKind::Drag
                | MessageKind::ServerCutText
                | MessageKind::UserRequest
        )
    }

    pub fn kind(&self) -> MessageKind {
        self.kind
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub(crate) fn payload(&self) -> &[u8] {
        match self.kind {
            MessageKind::Rectangle { .. } => &self.bytes[RECT_HEADER..],
            _ => &self.bytes,
        }
    }

    // The bytes that carry the content of the pasteboard, cut text, a drag or a user request,
    // zeroed, so that a recording keeps the framing and none of it.
    pub fn redact(&mut self) {
        let keep = match self.kind {
            MessageKind::Pasteboard | MessageKind::Drag => 16,
            MessageKind::ServerCutText => 8,
            MessageKind::UserRequest => 18,
            _ => return,
        };
        let keep = keep.min(self.bytes.len());
        self.bytes[keep..].fill(0);
    }
}

// Cuts the Mac's decrypted stream into messages. Cheap: it reads headers and lengths, refuses
// any length past its cap, copies each message out once and decodes nothing. Any split of the
// input gives the same messages.
#[derive(Debug, Default)]
pub struct MessageSplitter {
    rectangles_left: Option<u16>,
    end_due: bool,
}

impl MessageSplitter {
    pub fn new() -> Self {
        Self::default()
    }

    // Takes the next whole message from the reader's plaintext, if one has arrived. An error
    // ends the session: the stream cannot be followed past a message it cannot frame.
    pub fn next_from(
        &mut self,
        reader: &mut SessionReader,
    ) -> Result<Option<ServerMessage>, Error> {
        let result = self.split(reader.plaintext(), |encoding| {
            reader.check_rectangle_encoding(encoding)
        });
        match result {
            Ok(Some((message, used))) => {
                reader.consume(used)?;
                Ok(Some(message))
            }
            Ok(None) => Ok(None),
            Err(error) => {
                reader.fail();
                Err(error)
            }
        }
    }

    // The next whole message at the start of `input`, and how many bytes it took.
    pub fn next(&mut self, input: &[u8]) -> Result<Option<(ServerMessage, usize)>, Error> {
        self.split(input, |encoding| {
            if encoding == messages::ENCODING_REKEY {
                return Err(Error::UnrequestedRekey);
            }
            Ok(())
        })
    }

    fn split(
        &mut self,
        input: &[u8],
        check: impl FnOnce(i32) -> Result<(), Error>,
    ) -> Result<Option<(ServerMessage, usize)>, Error> {
        if self.end_due {
            self.end_due = false;
            self.rectangles_left = None;
            return Ok(Some((message(MessageKind::UpdateEnd, &[]), 0)));
        }
        if let Some(left) = self.rectangles_left {
            return self.rectangle(input, left, check);
        }
        let Some(&message_type) = input.first() else {
            return Ok(None);
        };
        let (kind, len) = match message_type {
            0x00 => {
                let Some(header) = input.get(..4) else {
                    return Ok(None);
                };
                let rectangles = be_u16(&header[2..]);
                self.rectangles_left = Some(rectangles);
                self.end_due = rectangles == 0;
                return Ok(Some((
                    message(MessageKind::UpdateBegin { rectangles }, header),
                    4,
                )));
            }
            0x01 => match input.get(4..6) {
                Some(count) => (MessageKind::ColourMap, 6 + 6 * usize::from(be_u16(count))),
                None => return Ok(None),
            },
            0x02 => (MessageKind::Bell, 1),
            0x03 => match input.get(4..8) {
                Some(len) => (
                    MessageKind::ServerCutText,
                    8 + capped(be_u32(len), MAX_CUT_TEXT, "the Mac's cut text")?,
                ),
                None => return Ok(None),
            },
            0x14 => match input.get(2..4) {
                Some(len) => (
                    MessageKind::MiscStatus,
                    4 + capped(u32::from(be_u16(len)), MAX_MISC_STATUS, "a MiscStatus")?,
                ),
                None => return Ok(None),
            },
            0x1f => match input.get(8..16) {
                Some(sizes) => {
                    capped(be_u32(sizes), MAX_ARCHIVE, "the Mac's pasteboard")?;
                    let compressed =
                        capped(be_u32(&sizes[4..]), MAX_ARCHIVE, "the Mac's pasteboard")?;
                    (MessageKind::Pasteboard, 16 + compressed)
                }
                None => return Ok(None),
            },
            0x20 => match input.get(8..16) {
                Some(sizes) => {
                    capped(be_u32(sizes), MAX_ARCHIVE - 1, "a drag on the Mac")?;
                    let rest = capped(be_u32(&sizes[4..]), MAX_ARCHIVE - 1, "a drag on the Mac")?;
                    (MessageKind::Drag, 16 + rest)
                }
                None => return Ok(None),
            },
            0x23 => match input.get(2..4) {
                Some(size) => (
                    MessageKind::UserRequest,
                    18 + usize::from(be_u16(size)).saturating_sub(14),
                ),
                None => return Ok(None),
            },
            other => {
                return Err(Error::protocol(format!(
                    "the Mac sent message type {other:#04x}, whose length is unknown"
                )));
            }
        };
        Ok(input.get(..len).map(|bytes| (message(kind, bytes), len)))
    }

    fn rectangle(
        &mut self,
        input: &[u8],
        left: u16,
        check: impl FnOnce(i32) -> Result<(), Error>,
    ) -> Result<Option<(ServerMessage, usize)>, Error> {
        let Some(header) = input.get(..RECT_HEADER) else {
            return Ok(None);
        };
        let rect = Rect::new(
            be_u16(header),
            be_u16(&header[2..]),
            be_u16(&header[4..]),
            be_u16(&header[6..]),
        );
        let encoding = be_u32(&header[8..]).cast_signed();
        check(encoding)?;
        let rest = &input[RECT_HEADER..];
        let Some(payload) = payload_len(encoding, rect, rest)? else {
            return Ok(None);
        };
        let len = RECT_HEADER + payload;
        let Some(bytes) = input.get(..len) else {
            return Ok(None);
        };
        let left = left - 1;
        self.rectangles_left = Some(left);
        self.end_due = left == 0 || encoding == encoding::LAST_RECT;
        Ok(Some((
            message(MessageKind::Rectangle { rect, encoding }, bytes),
            len,
        )))
    }
}

fn message(kind: MessageKind, bytes: &[u8]) -> ServerMessage {
    ServerMessage {
        kind,
        bytes: bytes.to_vec(),
    }
}

fn capped(len: u32, max: usize, what: &str) -> Result<usize, Error> {
    let len = len as usize;
    if len > max {
        return Err(Error::protocol(format!("{what} claims {len} bytes")));
    }
    Ok(len)
}

// zlib's compressBound: the most deflate makes of `len` bytes, its header and trailer included.
fn compress_bound(len: usize) -> usize {
    len + (len >> 12) + (len >> 14) + (len >> 25) + 13
}

fn payload_len(encoding: i32, rect: Rect, rest: &[u8]) -> Result<Option<usize>, Error> {
    let prefixed_u32 = |at: usize, max: usize, what: &str| -> Result<Option<usize>, Error> {
        match rest.get(at..at + 4) {
            Some(len) => Ok(Some(at + 4 + capped(be_u32(len), max, what)?)),
            None => Ok(None),
        }
    };
    let pixel_bytes = || {
        let pixels = rect.area() as usize;
        if pixels > MAX_FRAMEBUFFER_PIXELS {
            return Err(Error::protocol(format!(
                "a rectangle of {}×{} is larger than this client takes",
                rect.width, rect.height
            )));
        }
        Ok(pixels * BYTES_PER_PIXEL)
    };
    match encoding {
        encoding::RAW => pixel_bytes().map(Some),
        // A ZRLE tile's subencoding byte and three-byte pixels take no more than four bytes a
        // pixel either.
        encoding::ZLIB | encoding::ZRLE => {
            prefixed_u32(0, compress_bound(pixel_bytes()?), "a zlib rectangle")
        }
        encoding::ADAPTIVE_TILES => {
            prefixed_u32(0, MAX_ADAPTIVE_PAYLOAD, "an Adaptive tile rectangle")
        }
        encoding::CURSOR => prefixed_u32(4, MAX_CURSOR_PAYLOAD, "a cursor"),
        encoding::CURSOR_POSITION | encoding::DESKTOP_SIZE | encoding::LAST_RECT => Ok(Some(0)),
        encoding::DISPLAY_LAYOUT
        | encoding::VENDOR_KEYSYMS
        | encoding::KEYBOARD_SOURCE
        | encoding::DEVICE_INFO => Ok(rest.get(..2).map(|len| 2 + usize::from(be_u16(len)))),
        encoding::DISPLAY_INFO => match rest.get(..DISPLAY_INFO_HEAD) {
            Some(head) => {
                let count = usize::from(be_u16(&head[8..]));
                if count > MAX_DISPLAY_INFO_RECORDS {
                    return Err(Error::protocol(format!(
                        "DisplayInfo lists {count} displays"
                    )));
                }
                Ok(Some(DISPLAY_INFO_HEAD + count * DISPLAY_INFO_RECORD))
            }
            None => Ok(None),
        },
        encoding::REKEY => Err(Error::UnrequestedRekey),
        other => Err(Error::protocol(format!(
            "the Mac sent a rectangle in encoding {other} ({other:#x}), which this client did \
             not list"
        ))),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn rect_bytes(rect: Rect, encoding: i32, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for v in [rect.x, rect.y, rect.width, rect.height] {
            out.extend_from_slice(&v.to_be_bytes());
        }
        out.extend_from_slice(&encoding.to_be_bytes());
        out.extend_from_slice(payload);
        out
    }

    fn all(splitter: &mut MessageSplitter, mut input: &[u8]) -> Vec<ServerMessage> {
        let mut out = Vec::new();
        while let Some((message, used)) = splitter.next(input).unwrap() {
            input = &input[used..];
            out.push(message);
        }
        assert!(input.is_empty(), "{} bytes left", input.len());
        out
    }

    fn sample() -> Vec<u8> {
        let mut stream = vec![0x00, 0x00, 0x00, 0x03];
        stream.extend(rect_bytes(
            Rect::new(1, 2, 2, 1),
            0,
            &[1, 2, 3, 4, 5, 6, 7, 8],
        ));
        stream.extend(rect_bytes(
            Rect::new(0, 0, 8, 8),
            6,
            &[0, 0, 0, 2, 0xaa, 0xbb],
        ));
        stream.extend(rect_bytes(
            Rect::new(3, 4, 0, 0),
            encoding::CURSOR_POSITION,
            &[],
        ));
        stream.extend([0x14, 0, 0, 4, 0, 1, 0, 4]);
        stream.push(0x02);
        stream.extend([0x00, 0x00, 0xff, 0xff]);
        stream.extend(rect_bytes(
            Rect::default(),
            encoding::KEYBOARD_SOURCE,
            &[0, 2, 9, 9],
        ));
        stream.extend(rect_bytes(Rect::default(), encoding::LAST_RECT, &[]));
        stream.extend([0x00, 0x00, 0x00, 0x00]);
        stream
    }

    #[test]
    fn cuts_updates_into_rectangles_and_ends_them() {
        let messages = all(&mut MessageSplitter::new(), &sample());
        let kinds: Vec<MessageKind> = messages.iter().map(ServerMessage::kind).collect();
        assert_eq!(
            kinds,
            [
                MessageKind::UpdateBegin { rectangles: 3 },
                MessageKind::Rectangle {
                    rect: Rect::new(1, 2, 2, 1),
                    encoding: 0
                },
                MessageKind::Rectangle {
                    rect: Rect::new(0, 0, 8, 8),
                    encoding: 6
                },
                MessageKind::Rectangle {
                    rect: Rect::new(3, 4, 0, 0),
                    encoding: encoding::CURSOR_POSITION
                },
                MessageKind::UpdateEnd,
                MessageKind::MiscStatus,
                MessageKind::Bell,
                MessageKind::UpdateBegin { rectangles: 0xffff },
                MessageKind::Rectangle {
                    rect: Rect::default(),
                    encoding: encoding::KEYBOARD_SOURCE
                },
                MessageKind::Rectangle {
                    rect: Rect::default(),
                    encoding: encoding::LAST_RECT
                },
                MessageKind::UpdateEnd,
                MessageKind::UpdateBegin { rectangles: 0 },
                MessageKind::UpdateEnd,
            ]
        );
        assert_eq!(messages[1].payload(), &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(messages[2].payload(), &[0, 0, 0, 2, 0xaa, 0xbb]);
        let total: usize = messages.iter().map(ServerMessage::len).sum();
        assert_eq!(total, sample().len());
    }

    #[test]
    fn any_split_gives_the_same_messages() {
        let stream = sample();
        let whole = all(&mut MessageSplitter::new(), &stream);
        for step in [1, 2, 3, 5, 7] {
            let mut splitter = MessageSplitter::new();
            let mut buffer = Vec::new();
            let mut got = Vec::new();
            for piece in stream.chunks(step) {
                buffer.extend_from_slice(piece);
                while let Some((message, used)) = splitter.next(&buffer).unwrap() {
                    buffer.drain(..used);
                    got.push(message);
                }
            }
            assert_eq!(got, whole, "step {step}");
        }
    }

    #[test]
    fn refuses_what_it_cannot_frame() {
        let mut stream = vec![0x00, 0x00, 0x00, 0x01];
        stream.extend(rect_bytes(Rect::default(), encoding::REKEY, &[0; 36]));
        let mut splitter = MessageSplitter::new();
        splitter.next(&stream).unwrap();
        assert!(matches!(
            splitter.next(&stream[4..]),
            Err(Error::UnrequestedRekey)
        ));
        for bad in [
            vec![0x15, 0, 0, 0],
            vec![0x03, 0, 0, 0, 0xff, 0xff, 0xff, 0xff],
            vec![0x14, 0, 0x01, 0x00],
            [
                vec![0x1f, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
                vec![0x07, 0, 0, 0],
            ]
            .concat(),
        ] {
            assert!(MessageSplitter::new().next(&bad).is_err(), "{bad:?}");
        }
        let mut huge = vec![0x00, 0x00, 0x00, 0x01];
        huge.extend(rect_bytes(Rect::new(0, 0, 8192, 8193), 0, &[]));
        let mut splitter = MessageSplitter::new();
        splitter.next(&huge).unwrap();
        assert!(splitter.next(&huge[4..]).is_err());
        let mut unknown = vec![0x00, 0x00, 0x00, 0x01];
        unknown.extend(rect_bytes(Rect::default(), -239, &[]));
        let mut splitter = MessageSplitter::new();
        splitter.next(&unknown).unwrap();
        assert!(splitter.next(&unknown[4..]).is_err());
    }

    #[test]
    fn frames_every_message_and_rectangle_by_its_documented_length() {
        let mut stream = vec![0x01, 0, 0, 0, 0, 2];
        stream.extend([7; 12]);
        stream.extend([0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 1, 2, 3]);
        stream.extend([0x23, 0, 0, 16]);
        stream.extend([0; 14]);
        stream.extend([4, 5]);
        stream.extend([0x23, 0, 0, 2]);
        stream.extend([0; 14]);
        stream.extend([0x00, 0x00, 0x00, 0x02]);
        let mut display_info = vec![0, 8, 0, 8, 0, 0, 0, 0, 0, 2];
        display_info.extend([9; 2 * 0x1c]);
        stream.extend(rect_bytes(
            Rect::default(),
            encoding::DISPLAY_INFO,
            &display_info,
        ));
        stream.extend(rect_bytes(
            Rect::default(),
            encoding::DEVICE_INFO,
            &[0, 3, 1, 2, 3],
        ));
        let messages = all(&mut MessageSplitter::new(), &stream);
        let lens: Vec<(MessageKind, usize)> =
            messages.iter().map(|m| (m.kind(), m.len())).collect();
        assert_eq!(lens[0], (MessageKind::ColourMap, 18));
        assert_eq!(lens[1], (MessageKind::Drag, 19));
        assert_eq!(lens[2], (MessageKind::UserRequest, 20));
        assert_eq!(lens[3], (MessageKind::UserRequest, 18));
        assert_eq!(lens[5].1, 12 + 10 + 2 * 0x1c);
        assert_eq!(lens[6].1, 12 + 5);
        assert_eq!(lens[7], (MessageKind::UpdateEnd, 0));
    }

    #[test]
    fn a_framing_error_fails_the_session() {
        use crate::record::Keys;
        use crate::session::Session;
        let keys = Keys {
            key: [1; 16],
            iv: [2; 16],
        };
        let mut mac = Session::new(&keys);
        let (mut reader, writer) = Session::new(&keys).split();
        reader
            .decrypt(&mac.encrypt_message(&[0x02, 0x99]).unwrap())
            .unwrap();
        let mut splitter = MessageSplitter::new();
        assert_eq!(
            splitter.next_from(&mut reader).unwrap().unwrap().kind(),
            MessageKind::Bell
        );
        assert!(splitter.next_from(&mut reader).is_err());
        assert!(reader.is_failed() && writer.is_failed());
    }

    #[test]
    fn redacts_the_content_and_keeps_the_framing() {
        let mut pasteboard = vec![0x1f, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 3, 0, 0, 0, 3];
        pasteboard.extend([0xaa, 0xbb, 0xcc]);
        let mut cut_text = vec![0x03, 0, 0, 0, 0, 0, 0, 3];
        cut_text.extend(b"abc");
        let mut drag = vec![0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 2];
        drag.extend([0xdd, 0xee]);
        let mut request = vec![0x23, 0, 0, 16];
        request.extend([0x11; 14]);
        request.extend([0x22, 0x33]);
        for (stream, kept, kind) in [
            (pasteboard, 16, MessageKind::Pasteboard),
            (cut_text, 8, MessageKind::ServerCutText),
            (drag, 16, MessageKind::Drag),
            (request, 18, MessageKind::UserRequest),
        ] {
            let (mut message, used) = MessageSplitter::new().next(&stream).unwrap().unwrap();
            assert_eq!((message.kind(), used), (kind, stream.len()));
            message.redact();
            assert_eq!(&message.bytes()[..kept], &stream[..kept], "{kind:?}");
            assert!(message.bytes()[kept..].iter().all(|&b| b == 0), "{kind:?}");
            assert_eq!(message.len(), stream.len());
        }
        let mut bell = MessageSplitter::new().next(&[0x02]).unwrap().unwrap().0;
        bell.redact();
        assert_eq!(bell.bytes(), &[0x02]);
    }

    fn one_rectangle(rect: Rect, encoding: i32, payload: &[u8]) -> Result<usize, Error> {
        let mut stream = vec![0x00, 0x00, 0x00, 0x01];
        stream.extend(rect_bytes(rect, encoding, payload));
        let mut splitter = MessageSplitter::new();
        splitter.next(&stream)?;
        Ok(splitter.next(&stream[4..])?.map_or(0, |(_, used)| used))
    }

    #[test]
    fn caps_every_length_before_it_waits_for_the_bytes() {
        let len = |n: usize| (n as u32).to_be_bytes();
        let cursor = |n: usize| [&[0, 0, 0, 1][..], &len(n)].concat();
        let rect = Rect::new(0, 0, 4, 4);
        assert_eq!(
            one_rectangle(rect, encoding::CURSOR, &cursor(MAX_CURSOR_PAYLOAD)).unwrap(),
            0,
            "a cursor at the cap waits for its bytes"
        );
        assert!(one_rectangle(rect, encoding::CURSOR, &cursor(MAX_CURSOR_PAYLOAD + 1)).is_err());
        let bound = compress_bound(16 * 4);
        assert_eq!(bound, 64 + 13);
        assert_eq!(one_rectangle(rect, encoding::ZLIB, &len(bound)).unwrap(), 0);
        assert!(one_rectangle(rect, encoding::ZLIB, &len(bound + 1)).is_err());
        assert!(one_rectangle(rect, encoding::ZRLE, &len(bound + 1)).is_err());
        assert_eq!(
            compress_bound(1 << 26),
            (1 << 26) + (1 << 14) + (1 << 12) + 2 + 13
        );
        let wide = Rect::new(0, 0, 8192, 8193);
        assert!(one_rectangle(wide, encoding::ZLIB, &len(0)).is_err());
        assert!(one_rectangle(wide, encoding::RAW, &[]).is_err());
        assert_eq!(
            one_rectangle(Rect::new(0, 0, 8192, 8192), encoding::RAW, &[]).unwrap(),
            0,
            "a raw rectangle as large as the largest framebuffer"
        );
        let tiles = Rect::default();
        assert_eq!(
            one_rectangle(tiles, encoding::ADAPTIVE_TILES, &len(MAX_ADAPTIVE_PAYLOAD)).unwrap(),
            0
        );
        assert!(one_rectangle(tiles, encoding::ADAPTIVE_TILES, &len(100_000_001)).is_err());
        let mut display_info = vec![0, 8, 0, 8, 0, 0, 0, 0, 0, 64];
        assert_eq!(
            one_rectangle(Rect::default(), encoding::DISPLAY_INFO, &display_info).unwrap(),
            0
        );
        display_info[9] = 65;
        assert!(one_rectangle(Rect::default(), encoding::DISPLAY_INFO, &display_info).is_err());
        let drag = |first: u32, rest: u32| {
            let mut message = vec![0x20, 0, 0, 0, 0, 0, 0, 0];
            message.extend(first.to_be_bytes());
            message.extend(rest.to_be_bytes());
            MessageSplitter::new().next(&message).map(|m| m.is_some())
        };
        assert!(!drag(0, (MAX_ARCHIVE - 1) as u32).unwrap());
        assert!(drag(0, MAX_ARCHIVE as u32).is_err());
        assert!(drag(MAX_ARCHIVE as u32, 0).is_err());
    }
}
