use crate::framebuffer::Rect;
use crate::session::InputCipher;
use crate::{Error, wire};

// 32 bits a pixel, depth 24, true colour, little-endian with red at bit 16: blue, green, red and
// an unused byte in memory, the order of a BGRA texture.
pub const SET_PIXEL_FORMAT_BGRX: [u8; 20] = [
    0x00, 0, 0, 0, // type, padding
    32, 24, 0, 1, // bits per pixel, depth, big-endian, true colour
    0, 255, 0, 255, 0, 255, // red, green and blue maximum
    16, 8, 0, // red, green and blue shift
    0, 0, 0, // padding
];

// The interval word of AutoFrameBufferUpdate that turns the Mac's pushed updates off.
pub const PUSH_PAUSED: u32 = u32::MAX;

const SET_DISPLAY: u8 = 0x0d;
const EVENT_2: u8 = 0x17;
const MAX_INPUT_SOURCE_LEN: usize = 1024;

pub fn framebuffer_update_request(incremental: bool, rect: Rect) -> [u8; 10] {
    let mut out = [0u8; 10];
    out[0] = 0x03;
    out[1] = u8::from(incremental);
    put_rect(&mut out[2..], rect);
    out
}

// Apple's viewer arms a running Standard session with interval 0, the Mac then pushing every
// change as fast as it captures, and arms PUSH_PAUSED while it is hidden. The rectangle is the
// whole framebuffer: a different one mid-session corrupts later updates.
pub fn auto_framebuffer_update(interval_us: u32, rect: Rect) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0] = 0x09;
    out[2..4].copy_from_slice(&1u16.to_be_bytes());
    out[4..8].copy_from_slice(&interval_us.to_be_bytes());
    put_rect(&mut out[8..], rect);
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplaySelection {
    All,
    Display(u32),
}

pub fn set_display(selection: DisplaySelection) -> [u8; 8] {
    let mut out = [0u8; 8];
    out[0] = SET_DISPLAY;
    match selection {
        DisplaySelection::All => out[1] = 1,
        DisplaySelection::Display(id) => out[4..8].copy_from_slice(&id.to_be_bytes()),
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Observe = 0,
    Control = 1,
    // Control with the Mac's own keyboard and mouse held off, where the connection may do that.
    ControlExclusively = 2,
}

pub fn set_mode(mode: Mode) -> [u8; 4] {
    [0x0a, 0, 0, mode as u8]
}

// Modifiers follow the keysym: send Command as Super_L/R and Option as Meta_L/R, since the Mac
// maps Alt to Command, and under Caps Lock send shortcuts with the lowercase keysym.
pub fn key_event(keysym: u32, down: bool) -> [u8; 8] {
    let mut out = [0x04, u8::from(down), 0, 0, 0, 0, 0, 0];
    out[4..].copy_from_slice(&keysym.to_be_bytes());
    out
}

// The Mac reads the mask of RFB 003.889 as CGMouseButton numbers, so right is bit 1 and middle
// bit 2, not the other way round as RFB has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buttons(pub u8);

impl Buttons {
    pub const NONE: Self = Self(0);
    pub const LEFT: Self = Self(0x01);
    pub const RIGHT: Self = Self(0x02);
    pub const MIDDLE: Self = Self(0x04);

    pub fn with(self, other: Buttons) -> Self {
        Self(self.0 | other.0)
    }
}

// A move. Presses and releases go as click_event, which carries the click count.
pub fn pointer_event(buttons: Buttons, x: u16, y: u16) -> [u8; 6] {
    let mut out = [0x05, buttons.0, 0, 0, 0, 0];
    out[2..4].copy_from_slice(&x.to_be_bytes());
    out[4..6].copy_from_slice(&y.to_be_bytes());
    out
}

// A press or a release in Apple's encrypted input event (0x10), with the click count AppKit gave
// the press, at most 7; a release repeats its press's count. Without a count the Mac chains clicks
// by a double-click interval its agent read at login.
pub fn click_event(
    cipher: &InputCipher,
    buttons: Buttons,
    x: u16,
    y: u16,
    clicks: Option<u8>,
) -> [u8; 18] {
    let mut block = [0u8; 16];
    // All ones where the viewer's clock would go: the Mac times the event itself.
    block[6..10].copy_from_slice(&u32::MAX.to_be_bytes());
    block[10] = 0xff;
    block[11] = buttons.0;
    block[12..14].copy_from_slice(&x.to_be_bytes());
    block[14..16].copy_from_slice(&y.to_be_bytes());
    cipher.encrypt_block(&mut block);
    let mut out = [0u8; 18];
    out[0] = 0x10;
    out[1] = clicks.map_or(0, |count| 0x01 | count.clamp(1, 7) << 1);
    out[2..].copy_from_slice(&block);
    out
}

// macOS's own phase values, which the Mac posts as they come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GesturePhase {
    #[default]
    None = 0,
    Began = 1,
    Changed = 2,
    Ended = 4,
    Cancelled = 8,
    MayBegin = 128,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MomentumPhase {
    #[default]
    None = 0,
    Began = 1,
    Changed = 2,
    Ended = 3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollFlags(pub u32);

impl ScrollFlags {
    pub const INSTANT_MOUSER: Self = Self(0x01);
    // kCGScrollWheelEventIsContinuous: applications read the point delta, a precise scroll.
    pub const CONTINUOUS: Self = Self(0x02);
    pub const INVERTED_BY_DEVICE: Self = Self(0x04);
}

// The fields of a scroll-wheel CGEvent, which the Mac's agent copies into the event it posts.
// Each triple is horizontal, vertical, then a third axis; up and left are positive, as macOS
// counts them, so a delta taken from an NSEvent goes as it is, never inverted again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollWheel {
    pub lines: [i16; 3],
    // 16.16 fixed point.
    pub fixed_lines: [i32; 3],
    pub points: [i32; 3],
    pub phase: GesturePhase,
    pub momentum: MomentumPhase,
    pub count: u32,
    pub flags: ScrollFlags,
    pub x: u16,
    pub y: u16,
}

impl ScrollWheel {
    const POINTS_PER_LINE: i64 = 10;

    // A precise scroll of `dx`, `dy` points, with the line deltas an older application reads.
    pub fn precise(
        dx: i32,
        dy: i32,
        x: u16,
        y: u16,
        phase: GesturePhase,
        momentum: MomentumPhase,
    ) -> Self {
        let lines = |points: i32| {
            (i64::from(points) / Self::POINTS_PER_LINE).clamp(i16::MIN.into(), i16::MAX.into())
                as i16
        };
        let fixed = |points: i32| {
            (i64::from(points) * 65_536 / Self::POINTS_PER_LINE)
                .clamp(i32::MIN.into(), i32::MAX.into()) as i32
        };
        Self {
            lines: [lines(dx), lines(dy), 0],
            fixed_lines: [fixed(dx), fixed(dy), 0],
            points: [dx, dy, 0],
            phase,
            momentum,
            count: 0,
            flags: ScrollFlags::CONTINUOUS,
            x,
            y,
        }
    }
}

// Kind 11 of the second event message, laid out as zDesk checked it against macOS 26. OpenSSC's
// older notes place the point deltas and phases elsewhere; which holds on 27 is still to be
// confirmed live.
pub fn scroll_wheel(scroll: &ScrollWheel) -> [u8; 58] {
    let mut out = [0u8; 58];
    event_2_header(&mut out, 1, 11);
    let mut at = 8;
    for value in scroll.lines {
        out[at..at + 2].copy_from_slice(&value.to_be_bytes());
        at += 2;
    }
    for value in scroll.fixed_lines.into_iter().chain(scroll.points) {
        out[at..at + 4].copy_from_slice(&value.to_be_bytes());
        at += 4;
    }
    for value in [
        scroll.phase as u32,
        scroll.momentum as u32,
        scroll.count,
        scroll.flags.0,
    ] {
        out[at..at + 4].copy_from_slice(&value.to_be_bytes());
        at += 4;
    }
    out[54..56].copy_from_slice(&scroll.x.to_be_bytes());
    out[56..58].copy_from_slice(&scroll.y.to_be_bytes());
    out
}

// The mask the Mac gives a gesture message of version 1, which has none.
pub const DEFAULT_GESTURE_MASK: u64 = 4;

// A pinch: `by` is how much larger since the last event, as AppKit's magnification counts it.
pub fn magnify(by: f64, x: u16, y: u16, phase: GesturePhase, mask: u64) -> [u8; 36] {
    gesture_v2(3, by, x, y, phase, mask)
}

// Degrees since the last event, counterclockwise positive.
pub fn rotate(degrees: f64, x: u16, y: u16, phase: GesturePhase, mask: u64) -> [u8; 36] {
    gesture_v2(5, degrees, x, y, phase, mask)
}

pub fn smart_magnify(x: u16, y: u16) -> [u8; 12] {
    point_event(4, x, y)
}

// A force click's Look Up. Only OpenSSC documents it; no reference has seen it work.
pub fn quick_look(x: u16, y: u16) -> [u8; 12] {
    point_event(7, x, y)
}

// The HID event type of a trackpad's scroll, the series that "swipe between pages" follows.
pub const GESTURE_SERIES_SCROLL: u32 = 6;

pub fn gesture_series_begin(series: u32, x: u16, y: u16) -> [u8; 16] {
    gesture_series(1, series, x, y)
}

pub fn gesture_series_end(series: u32, x: u16, y: u16) -> [u8; 16] {
    gesture_series(2, series, x, y)
}

// Sent before each scroll of a trackpad's gesture, with the same distance.
#[allow(clippy::too_many_arguments)]
pub fn gesture_scroll(
    dx: f32,
    dy: f32,
    dz: f32,
    natural: bool,
    phase: GesturePhase,
    mask: u32,
    x: u16,
    y: u16,
) -> [u8; 36] {
    let mut out = [0u8; 36];
    event_2_header(&mut out, 1, 8);
    out[8..12].copy_from_slice(&dx.to_be_bytes());
    out[12..16].copy_from_slice(&dy.to_be_bytes());
    out[16..20].copy_from_slice(&dz.to_be_bytes());
    out[20..24].copy_from_slice(&u32::from(natural).to_be_bytes());
    out[24..28].copy_from_slice(&(phase as u32).to_be_bytes());
    out[28..32].copy_from_slice(&mask.to_be_bytes());
    out[32..34].copy_from_slice(&x.to_be_bytes());
    out[34..36].copy_from_slice(&y.to_be_bytes());
    out
}

// Makes the Mac switch its user's input source to `id`, such as com.apple.keylayout.ABC, so that
// it maps keysyms to characters as the local layout does.
pub fn set_keyboard_input_source(id: &str) -> Result<Vec<u8>, Error> {
    if id.is_empty() || id.len() > MAX_INPUT_SOURCE_LEN || id.contains('\0') {
        return Err(Error::InvalidInput(
            "an input source ID is 1 to 1024 bytes long, without NUL",
        ));
    }
    let mut out = vec![0x1a, 0x00];
    wire::put_u16(&mut out, 4 + id.len());
    // The version, unmeasured: 1, as the Mac's own keyboard-source rectangle has it.
    wire::put_u16(&mut out, 1);
    wire::put_u16(&mut out, id.len());
    out.extend_from_slice(id.as_bytes());
    Ok(out)
}

// The Mac's agent watches its pasteboard and announces each change with MiscStatus 2.
pub fn auto_pasteboard(watch: bool) -> [u8; 8] {
    [0x15, 0, 0, if watch { 1 } else { 2 }, 0, 0, 0, 0]
}

fn put_rect(out: &mut [u8], rect: Rect) {
    for (slot, value) in
        out.as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip([rect.x, rect.y, rect.width, rect.height])
    {
        slot.copy_from_slice(&value.to_be_bytes());
    }
}

fn event_2_header(out: &mut [u8], version: u16, kind: u16) {
    let size = (out.len() - 4) as u16;
    out[0] = EVENT_2;
    out[2..4].copy_from_slice(&size.to_be_bytes());
    out[4..6].copy_from_slice(&version.to_be_bytes());
    out[6..8].copy_from_slice(&kind.to_be_bytes());
}

fn gesture_v2(kind: u16, value: f64, x: u16, y: u16, phase: GesturePhase, mask: u64) -> [u8; 36] {
    let mut out = [0u8; 36];
    event_2_header(&mut out, 2, kind);
    out[8..16].copy_from_slice(&value.to_be_bytes());
    out[16..18].copy_from_slice(&x.to_be_bytes());
    out[18..20].copy_from_slice(&y.to_be_bytes());
    out[20..28].copy_from_slice(&(phase as u64).to_be_bytes());
    out[28..36].copy_from_slice(&mask.to_be_bytes());
    out
}

fn point_event(kind: u16, x: u16, y: u16) -> [u8; 12] {
    let mut out = [0u8; 12];
    event_2_header(&mut out, 1, kind);
    out[8..10].copy_from_slice(&x.to_be_bytes());
    out[10..12].copy_from_slice(&y.to_be_bytes());
    out
}

fn gesture_series(kind: u16, series: u32, x: u16, y: u16) -> [u8; 16] {
    let mut out = [0u8; 16];
    event_2_header(&mut out, 1, kind);
    out[8..12].copy_from_slice(&series.to_be_bytes());
    out[12..14].copy_from_slice(&x.to_be_bytes());
    out[14..16].copy_from_slice(&y.to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use aes::Aes128;
    use aes::cipher::{BlockCipherDecrypt, KeyInit};

    use super::*;
    use crate::record::Keys;
    use crate::session::Session;

    fn h(text: &str) -> Vec<u8> {
        let digits: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        (0..digits.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&digits[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn standard_messages_are_byte_exact() {
        assert_eq!(
            SET_PIXEL_FORMAT_BGRX.to_vec(),
            h("00000000 20180001 00ff00ff 00ff1008 00000000")
        );
        assert_eq!(
            framebuffer_update_request(false, Rect::new(0, 0, 2940, 1846)).to_vec(),
            h("0300 0000 0000 0b7c 0736")
        );
        assert_eq!(
            framebuffer_update_request(true, Rect::new(1, 2, 3, 4)).to_vec(),
            h("0301 0001 0002 0003 0004")
        );
        assert_eq!(key_event(0xffeb, true).to_vec(), h("04010000 0000ffeb"));
        assert_eq!(key_event(0x61, false).to_vec(), h("04000000 00000061"));
        assert_eq!(
            pointer_event(Buttons::LEFT.with(Buttons::RIGHT), 300, 2).to_vec(),
            h("0503 012c 0002")
        );
    }

    #[test]
    fn apple_control_messages_are_byte_exact() {
        assert_eq!(
            auto_framebuffer_update(0, Rect::new(0, 0, 2940, 1846)).to_vec(),
            h("0900 0001 00000000 0000 0000 0b7c 0736")
        );
        assert_eq!(
            auto_framebuffer_update(PUSH_PAUSED, Rect::new(0, 0, 1, 1)).to_vec(),
            h("0900 0001 ffffffff 0000 0000 0001 0001")
        );
        assert_eq!(
            set_display(DisplaySelection::All).to_vec(),
            h("0d01 0000 00000000")
        );
        assert_eq!(
            set_display(DisplaySelection::Display(4)).to_vec(),
            h("0d00 0000 00000004")
        );
        assert_eq!(set_mode(Mode::Control).to_vec(), h("0a000001"));
        assert_eq!(set_mode(Mode::Observe).to_vec(), h("0a000000"));
        assert_eq!(auto_pasteboard(true).to_vec(), h("15000001 00000000"));
        assert_eq!(auto_pasteboard(false).to_vec(), h("15000002 00000000"));
        assert_eq!(
            set_keyboard_input_source("com.apple.keylayout.ABC").unwrap(),
            [
                h("1a00 001b 0001 0017"),
                b"com.apple.keylayout.ABC".to_vec()
            ]
            .concat()
        );
        assert!(set_keyboard_input_source("").is_err());
        assert!(set_keyboard_input_source("a\0b").is_err());
    }

    #[test]
    fn a_click_is_the_pointer_in_an_ecb_block_under_the_record_key() {
        let keys = Keys {
            key: [0x42; 16],
            iv: [0; 16],
        };
        let session = Session::new(&keys);
        let message = click_event(
            session.input_cipher(),
            Buttons::RIGHT,
            0x0102,
            0x0304,
            Some(2),
        );
        assert_eq!(message[0], 0x10);
        assert_eq!(message[1], 0x01 | 2 << 1);
        let mut block: [u8; 16] = message[2..].try_into().unwrap();
        Aes128::new((&[0x42u8; 16]).into()).decrypt_block((&mut block).into());
        assert_eq!(block.to_vec(), h("00000000 0000ffff ffffff02 01020304"));
        let without = click_event(session.input_cipher(), Buttons::NONE, 0, 0, None);
        assert_eq!(without[1], 0);
        assert_eq!(
            click_event(session.input_cipher(), Buttons::LEFT, 0, 0, Some(9))[1],
            0x0f
        );
        assert_eq!(
            click_event(session.input_cipher(), Buttons::LEFT, 0, 0, Some(0))[1],
            0x03
        );
    }

    #[test]
    fn a_scroll_is_58_bytes_as_zdesk_measured_it() {
        let scroll = ScrollWheel::precise(
            -40,
            25,
            100,
            200,
            GesturePhase::Changed,
            MomentumPhase::None,
        );
        assert_eq!(
            scroll_wheel(&scroll).to_vec(),
            h("1700 0036 0001 000b \
               fffc 0002 0000 \
               fffc0000 00028000 00000000 \
               ffffffd8 00000019 00000000 \
               00000002 00000000 00000000 00000002 \
               0064 00c8")
        );
        let momentum = ScrollWheel {
            momentum: MomentumPhase::Ended,
            flags: ScrollFlags(ScrollFlags::CONTINUOUS.0 | ScrollFlags::INVERTED_BY_DEVICE.0),
            count: 3,
            ..ScrollWheel::default()
        };
        let far = ScrollWheel::precise(
            i32::MAX,
            -400_000,
            0,
            0,
            GesturePhase::None,
            MomentumPhase::None,
        );
        assert_eq!(far.lines, [i16::MAX, i16::MIN, 0]);
        assert_eq!(far.fixed_lines[..2], [i32::MAX, i32::MIN]);
        let bytes = scroll_wheel(&momentum);
        assert_eq!(
            &bytes[38..54],
            &h("00000000 00000003 00000003 00000006")[..]
        );
    }

    #[test]
    fn gestures_are_byte_exact() {
        assert_eq!(
            smart_magnify(0x10, 0x20).to_vec(),
            h("1700 0008 0001 0004 0010 0020")
        );
        assert_eq!(
            quick_look(1, 2).to_vec(),
            h("1700 0008 0001 0007 0001 0002")
        );
        assert_eq!(
            magnify(0.1, 5, 6, GesturePhase::Began, DEFAULT_GESTURE_MASK).to_vec(),
            h("1700 0020 0002 0003 3fb999999999999a 0005 0006 \
               0000000000000001 0000000000000004")
        );
        assert_eq!(
            rotate(-90.0, 0, 0, GesturePhase::Ended, 4)[..16].to_vec(),
            h("1700 0020 0002 0005 c056800000000000")
        );
        assert_eq!(
            gesture_series_begin(GESTURE_SERIES_SCROLL, 7, 8).to_vec(),
            h("1700 000c 0001 0001 00000006 0007 0008")
        );
        assert_eq!(
            gesture_series_end(GESTURE_SERIES_SCROLL, 7, 8).to_vec(),
            h("1700 000c 0001 0002 00000006 0007 0008")
        );
        assert_eq!(
            gesture_scroll(1.0, -2.0, 0.0, true, GesturePhase::Changed, 0, 9, 10).to_vec(),
            h(
                "1700 0020 0001 0008 3f800000 c0000000 00000000 00000001 00000002 00000000 \
               0009 000a"
            )
        );
    }
}
