use crate::wire::put_u16;

pub const RAW: i32 = 0;
pub const ZLIB: i32 = 6;
pub const ZRLE: i32 = 16;
pub const ADAPTIVE_TILES: i32 = 0x3f3;
pub const CURSOR_POSITION: i32 = 0x44c;
pub const DISPLAY_INFO: i32 = 0x44d;
pub const REKEY: i32 = 0x44f;
pub const CURSOR: i32 = 0x450;
pub const DISPLAY_LAYOUT: i32 = 0x451;
pub const VENDOR_KEYSYMS: i32 = 0x453;
pub const KEYBOARD_SOURCE: i32 = 0x455;
pub const DEVICE_INFO: i32 = 0x456;
pub const DESKTOP_SIZE: i32 = -223;
pub const LAST_RECT: i32 = -224;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    #[default]
    Full,
    Adaptive,
}

impl Quality {
    pub fn codec(self) -> i32 {
        match self {
            Self::Full => ZLIB,
            Self::Adaptive => ADAPTIVE_TILES,
        }
    }
}

// What SetEncodings lists, in order. The Mac codes every rectangle in the first of zlib, ZRLE and
// its own codecs it finds in the list; the order of everything else makes no difference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Encodings(Vec<i32>);

impl Encodings {
    // As measured against macOS 27 and as zDesk lists them, after Apple's viewer: ZRLE follows
    // the codec as Apple's viewer lists it, and the Mac then sends the codec alone. Listing both
    // DisplayInfo and the layout is what makes the Mac send the layout.
    pub fn standard(quality: Quality) -> Self {
        Self(vec![
            RAW,
            CURSOR_POSITION,
            DISPLAY_INFO,
            REKEY,
            CURSOR,
            DISPLAY_LAYOUT,
            VENDOR_KEYSYMS,
            KEYBOARD_SOURCE,
            DESKTOP_SIZE,
            LAST_RECT,
            quality.codec(),
            ZRLE,
        ])
    }

    pub fn as_slice(&self) -> &[i32] {
        &self.0
    }

    pub fn message(&self) -> Vec<u8> {
        let mut out = vec![0x02, 0x00];
        put_u16(&mut out, self.0.len());
        for encoding in &self.0 {
            out.extend_from_slice(&encoding.to_be_bytes());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_standard_lists_are_the_measured_ones() {
        let full = Encodings::standard(Quality::Full).message();
        assert_eq!(
            hex(&full),
            "0200000c 00000000 0000044c 0000044d 0000044f 00000450 00000451 00000453 00000455 \
             ffffff21 ffffff20 00000006 00000010"
        );
        let adaptive = Encodings::standard(Quality::Adaptive);
        assert_eq!(adaptive.as_slice()[10], 0x3f3);
        assert_eq!(adaptive.as_slice()[11], 16);
    }

    fn hex(bytes: &[u8]) -> String {
        let mut text = String::new();
        for (i, b) in bytes.iter().enumerate() {
            if i > 0 && i % 4 == 0 {
                text.push(' ');
            }
            text.push_str(&format!("{b:02x}"));
        }
        text
    }
}
