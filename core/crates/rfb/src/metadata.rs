use crate::server_init::PixelFormat;
use crate::wire::Reader;
use crate::{Error, wire};

const LAYOUT_HEAD: usize = 0x14;
const LAYOUT_RECORD: usize = 0x38;
const MAX_DISPLAYS: usize = 25;

// Edges, not an origin and a size: a size is a difference of edges. A display left of or above
// the main one has negative edges in the Mac's arrangement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    pub top: i16,
    pub left: i16,
    pub bottom: i16,
    pub right: i16,
}

impl Edges {
    fn parse(bytes: &[u8]) -> Self {
        let at = |i: usize| wire::be_u16(&bytes[i..]).cast_signed();
        Self {
            top: at(0),
            left: at(2),
            bottom: at(4),
            right: at(6),
        }
    }

    pub fn width(&self) -> u16 {
        u16::try_from(i32::from(self.right) - i32::from(self.left)).unwrap_or(0)
    }

    pub fn height(&self) -> u16 {
        u16::try_from(i32::from(self.bottom) - i32::from(self.top)).unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayoutFlags(pub u32);

impl LayoutFlags {
    // On a virtual display, off the console, or on a headless Mac's framebuffer.
    pub fn virtual_or_off_console(self) -> bool {
        self.0 & 0x01 != 0
    }

    pub fn switchable(self) -> bool {
        self.0 & 0x02 != 0
    }

    pub fn on_console(self) -> bool {
        self.0 & 0x04 != 0
    }

    pub fn lock_screen(self) -> bool {
        self.0 & 0x08 != 0
    }

    pub fn login_window(self) -> bool {
        self.0 & 0x10 != 0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DisplayFlags(pub u32);

impl DisplayFlags {
    pub fn main(self) -> bool {
        self.0 & 0x01 != 0
    }

    pub fn mirrored(self) -> bool {
        self.0 & 0x02 != 0
    }

    pub fn dynamic(self) -> bool {
        self.0 & 0x04 != 0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DisplayRecord {
    pub id: u32,
    // The display's own pixels per point, 1.0 or 2.0; 0.0 when the Mac could not look it up.
    pub density: f64,
    // The factor SetServerScaling applied, 1.0 unless asked.
    pub server_scale: f64,
    pub points: Edges,
    // In framebuffer pixels, in the Mac's arrangement.
    pub pixels: Edges,
    pub flags: DisplayFlags,
    pub pixel_format: PixelFormat,
}

impl DisplayRecord {
    // As zDesk does, a record without a size or with a density outside 1 to 4 is dropped rather
    // than taking the whole layout with it; a layout arrives at every login and lock.
    fn usable(&self) -> bool {
        let sized = [self.points, self.pixels]
            .iter()
            .all(|edges| edges.width() > 0 && edges.height() > 0);
        sized && (self.density == 0.0 || (1.0..=4.0).contains(&self.density))
    }

    // Pixels per point as sent: the density after the server's scaling, from the record's own
    // two rectangles when the Mac states no density.
    pub fn effective_density(&self) -> f64 {
        if self.density > 0.0 && self.density.is_finite() {
            let scale = if self.server_scale > 0.0 && self.server_scale <= 1.0 {
                self.server_scale
            } else {
                1.0
            };
            return self.density * scale;
        }
        match self.points.width() {
            0 => 1.0,
            points => f64::from(self.pixels.width()) / f64::from(points),
        }
    }
}

// What the Mac sends whenever its displays, the one it sends or its session change, at every
// login, lock and user switch too. It drops the Mac's update arming.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub version: u16,
    pub desktop_points: (u16, u16),
    // The framebuffer's size in pixels, which follows the selection; authoritative.
    pub framebuffer: (u16, u16),
    // The display being sent, or None for all of them in one framebuffer.
    pub current: Option<u32>,
    pub flags: LayoutFlags,
    pub displays: Vec<DisplayRecord>,
    // Records left out of `displays` for having no size or an impossible density.
    pub skipped_displays: usize,
}

impl Layout {
    // The payload after its u16 length, which counts what follows it.
    pub(crate) fn parse(payload: &[u8]) -> Result<Self, Error> {
        const WHAT: &str = "the display layout";
        let mut reader = Reader::new(payload);
        let version = reader.u16(WHAT)?;
        let desktop_points = (reader.u16(WHAT)?, reader.u16(WHAT)?);
        let framebuffer = (reader.u16(WHAT)?, reader.u16(WHAT)?);
        let current = match reader.u32(WHAT)? {
            u32::MAX => None,
            id => Some(id),
        };
        let flags = LayoutFlags(reader.u32(WHAT)?);
        let count = usize::from(reader.u16(WHAT)?);
        if !(1..=MAX_DISPLAYS).contains(&count) {
            return Err(Error::protocol(format!("{WHAT} lists {count} displays")));
        }
        if payload.len() < LAYOUT_HEAD + count * LAYOUT_RECORD {
            return Err(Error::protocol(format!(
                "{WHAT} lists {count} displays in {} bytes",
                payload.len()
            )));
        }
        let (displays, unusable): (Vec<DisplayRecord>, Vec<DisplayRecord>) = payload[LAYOUT_HEAD..]
            .as_chunks::<LAYOUT_RECORD>()
            .0
            .iter()
            .take(count)
            .map(|record| DisplayRecord {
                density: f64::from_be_bytes(record[0..8].try_into().expect("8 bytes")),
                server_scale: f64::from_be_bytes(record[8..16].try_into().expect("8 bytes")),
                id: wire::be_u32(&record[0x10..]),
                points: Edges::parse(&record[0x14..0x1c]),
                pixels: Edges::parse(&record[0x1c..0x24]),
                flags: DisplayFlags(wire::be_u32(&record[0x24..])),
                pixel_format: PixelFormat::parse(record[0x28..0x38].try_into().expect("16 bytes")),
            })
            .partition(DisplayRecord::usable);
        if displays.is_empty() {
            return Err(Error::protocol(format!(
                "{WHAT} lists no usable display of {count}"
            )));
        }
        Ok(Self {
            version,
            desktop_points,
            framebuffer,
            current,
            flags,
            displays,
            skipped_displays: unusable.len(),
        })
    }

    pub fn main_display(&self) -> Option<&DisplayRecord> {
        self.displays.iter().find(|display| display.flags.main())
    }

    // Where each display lies in a combined framebuffer: its pixel edges moved so that the
    // leftmost and topmost display starts at 0. A single display is the whole framebuffer.
    pub fn regions(&self) -> Vec<(u32, crate::Rect)> {
        let shown: Vec<&DisplayRecord> = match self.current {
            Some(id) => self.displays.iter().filter(|d| d.id == id).collect(),
            None => self.displays.iter().collect(),
        };
        if self.current.is_some() || shown.len() == 1 {
            return shown
                .iter()
                .map(|d| {
                    let (w, h) = self.framebuffer;
                    (d.id, crate::Rect::new(0, 0, w, h))
                })
                .collect();
        }
        let left = shown.iter().map(|d| d.pixels.left).min().unwrap_or(0);
        let top = shown.iter().map(|d| d.pixels.top).min().unwrap_or(0);
        let mut seen = Vec::new();
        shown
            .iter()
            .filter(|d| {
                let origin = (d.pixels.left, d.pixels.top);
                let first = !seen.contains(&origin);
                seen.push(origin);
                first || !d.flags.mirrored()
            })
            .filter_map(|d| {
                let x = u16::try_from(i32::from(d.pixels.left) - i32::from(left)).ok()?;
                let y = u16::try_from(i32::from(d.pixels.top) - i32::from(top)).ok()?;
                let rect = crate::Rect::new(x, y, d.pixels.width(), d.pixels.height());
                let (w, h) = self.framebuffer;
                rect.fits_in(w, h).then_some((d.id, rect))
            })
            .collect()
    }
}

// The older display list, which the Mac sends only to a viewer that does not list the layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayInfo {
    pub width: u16,
    pub height: u16,
    pub flags: u32,
    // 28 bytes each, in a layout no reference documents.
    pub records: Vec<[u8; DISPLAY_INFO_RECORD]>,
}

pub(crate) const DISPLAY_INFO_HEAD: usize = 10;
pub(crate) const DISPLAY_INFO_RECORD: usize = 0x1c;

impl DisplayInfo {
    pub(crate) fn parse(payload: &[u8]) -> Result<Self, Error> {
        const WHAT: &str = "DisplayInfo";
        let mut reader = Reader::new(payload);
        let width = reader.u16(WHAT)?;
        let height = reader.u16(WHAT)?;
        let flags = reader.u32(WHAT)?;
        let count = usize::from(reader.u16(WHAT)?);
        let records = reader
            .take(count * DISPLAY_INFO_RECORD, WHAT)?
            .as_chunks::<DISPLAY_INFO_RECORD>()
            .0
            .to_vec();
        Ok(Self {
            width,
            height,
            flags,
            records,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyboardSource {
    // The Mac's current input source, such as com.apple.keylayout.ABC.
    pub id: String,
    // Keyboard focus is in a secure text field, such as a password prompt.
    pub secure_input: bool,
}

impl KeyboardSource {
    pub(crate) fn parse(payload: &[u8]) -> Result<Self, Error> {
        const WHAT: &str = "the keyboard source";
        let mut reader = Reader::new(payload);
        reader.u16(WHAT)?;
        let flags = reader.u32(WHAT)?;
        let len = usize::from(reader.u16(WHAT)?);
        let id = reader.take(len, WHAT)?;
        Ok(Self {
            id: String::from_utf8_lossy(id).into_owned(),
            secure_input: flags & 1 != 0,
        })
    }
}

pub(crate) fn parse_vendor_keysyms(payload: &[u8]) -> Result<Vec<u32>, Error> {
    const WHAT: &str = "the vendor keysyms";
    let mut reader = Reader::new(payload);
    reader.u16(WHAT)?;
    let count = usize::from(reader.u16(WHAT)?);
    (0..count).map(|_| reader.u32(WHAT)).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    // The Mac's hw.model, or "unknown".
    pub model: String,
    pub colour: String,
    pub enclosure_colour: String,
    pub housing_colour: Option<i32>,
    pub dynamic_drag: bool,
}

impl DeviceInfo {
    pub(crate) fn parse(payload: &[u8]) -> Result<Self, Error> {
        const WHAT: &str = "the device info";
        let mut reader = Reader::new(payload);
        reader.u16(WHAT)?;
        let version = reader.u32(WHAT)?;
        reader.u32(WHAT)?;
        let lens = [reader.u16(WHAT)?, reader.u16(WHAT)?, reader.u16(WHAT)?];
        let mut strings = lens.into_iter().map(|len| {
            let bytes = reader.take(usize::from(len), WHAT)?;
            let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            Ok::<String, Error>(String::from_utf8_lossy(&bytes[..end]).into_owned())
        });
        let model = strings.next().expect("three")?;
        let colour = strings.next().expect("three")?;
        let enclosure_colour = strings.next().expect("three")?;
        drop(strings);
        let housing_colour = (reader.remaining() >= 4)
            .then(|| reader.u32(WHAT).map(u32::cast_signed))
            .transpose()?;
        Ok(Self {
            model,
            colour,
            enclosure_colour,
            housing_colour,
            dynamic_drag: version & 1 != 0,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MiscStatus {
    // The Mac's user ended the session; the Mac closes it next.
    SessionEnded,
    PasteboardChanged,
    // The Mac needs the data of a flavor this client promised.
    PromisedDataWanted,
    // Nothing was sent for 2 s; the Mac checks every 2.1 s.
    Heartbeat,
    DisplaysAsleep,
    DisplaysAwake,
    ControlAllowed,
    ObserveOnly,
    PointerHidden,
    PointerShown,
    // Codes 13 and 14, the Mac's two busy-cursor notifications.
    BusyCursor(u16),
    // A login or logout at the Mac.
    UserSessionChanged,
    Other(u16),
}

impl MiscStatus {
    pub fn from_code(code: u16) -> Self {
        match code {
            1 => Self::SessionEnded,
            2 => Self::PasteboardChanged,
            3 => Self::PromisedDataWanted,
            4 => Self::Heartbeat,
            5 => Self::DisplaysAsleep,
            6 => Self::DisplaysAwake,
            9 => Self::ControlAllowed,
            10 => Self::ObserveOnly,
            11 => Self::PointerHidden,
            12 => Self::PointerShown,
            13 | 14 => Self::BusyCursor(code),
            17 => Self::UserSessionChanged,
            other => Self::Other(other),
        }
    }

    pub fn code(self) -> u16 {
        match self {
            Self::SessionEnded => 1,
            Self::PasteboardChanged => 2,
            Self::PromisedDataWanted => 3,
            Self::Heartbeat => 4,
            Self::DisplaysAsleep => 5,
            Self::DisplaysAwake => 6,
            Self::ControlAllowed => 9,
            Self::ObserveOnly => 10,
            Self::PointerHidden => 11,
            Self::PointerShown => 12,
            Self::BusyCursor(code) | Self::Other(code) => code,
            Self::UserSessionChanged => 17,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // A display as a test writes it: id, edges in points and in pixels, density, flags.
    pub(crate) struct TestDisplay {
        pub id: u32,
        pub points: (i16, i16, i16, i16),
        pub pixels: (i16, i16, i16, i16),
        pub density: f64,
        pub flags: u32,
    }

    // The payload of a layout rectangle, its u16 length first, as zDesk documents it.
    pub(crate) fn layout_payload(
        framebuffer: (u16, u16),
        current: Option<u32>,
        displays: &[TestDisplay],
    ) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&5u16.to_be_bytes());
        body.extend_from_slice(&1470u16.to_be_bytes());
        body.extend_from_slice(&923u16.to_be_bytes());
        body.extend_from_slice(&framebuffer.0.to_be_bytes());
        body.extend_from_slice(&framebuffer.1.to_be_bytes());
        body.extend_from_slice(&current.unwrap_or(u32::MAX).to_be_bytes());
        body.extend_from_slice(&4u32.to_be_bytes());
        body.extend_from_slice(&(displays.len() as u16).to_be_bytes());
        for display in displays {
            body.extend_from_slice(&display.density.to_be_bytes());
            body.extend_from_slice(&1.0f64.to_be_bytes());
            body.extend_from_slice(&display.id.to_be_bytes());
            for (t, l, b, r) in [display.points, display.pixels] {
                for v in [t, l, b, r] {
                    body.extend_from_slice(&v.to_be_bytes());
                }
            }
            body.extend_from_slice(&display.flags.to_be_bytes());
            body.extend_from_slice(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
        }
        let mut payload = (body.len() as u16).to_be_bytes().to_vec();
        payload.extend_from_slice(&body);
        payload
    }

    pub(crate) fn two_displays() -> Vec<TestDisplay> {
        vec![
            TestDisplay {
                id: 1,
                points: (0, 0, 923, 1470),
                pixels: (0, 0, 1846, 2940),
                density: 2.0,
                flags: 1,
            },
            TestDisplay {
                id: 3,
                points: (0, 1470, 1080, 3390),
                pixels: (0, 2940, 1080, 4860),
                density: 1.0,
                flags: 0,
            },
        ]
    }

    #[test]
    fn reads_a_layout_of_two_displays() {
        let payload = layout_payload((4860, 1846), None, &two_displays());
        assert_eq!(usize::from(wire::be_u16(&payload)), 0x14 + 2 * 0x38);
        let layout = Layout::parse(&payload[2..]).unwrap();
        assert_eq!(layout.version, 5);
        assert_eq!(layout.framebuffer, (4860, 1846));
        assert_eq!(layout.current, None);
        assert!(layout.flags.on_console());
        assert_eq!(layout.displays.len(), 2);
        let main = layout.main_display().unwrap();
        assert_eq!(main.id, 1);
        assert_eq!((main.points.width(), main.points.height()), (1470, 923));
        assert_eq!((main.pixels.width(), main.pixels.height()), (2940, 1846));
        assert_eq!(main.effective_density(), 2.0);
        assert_eq!(main.pixel_format.bits_per_pixel, 32);
        assert_eq!(
            layout.regions(),
            vec![
                (1, crate::Rect::new(0, 0, 2940, 1846)),
                (3, crate::Rect::new(2940, 0, 1920, 1080))
            ]
        );
        let one =
            Layout::parse(&layout_payload((2940, 1846), Some(1), &two_displays())[2..]).unwrap();
        assert_eq!(one.regions(), vec![(1, crate::Rect::new(0, 0, 2940, 1846))]);
    }

    #[test]
    fn places_displays_left_of_the_main_one_and_offers_one_of_a_mirror_set() {
        let displays = vec![
            TestDisplay {
                id: 1,
                points: (0, 0, 900, 1440),
                pixels: (0, 0, 900, 1440),
                density: 1.0,
                flags: 1,
            },
            TestDisplay {
                id: 2,
                points: (-100, -1280, 700, 0),
                pixels: (-100, -1280, 700, 0),
                density: 1.0,
                flags: 0,
            },
            TestDisplay {
                id: 3,
                points: (0, 0, 900, 1440),
                pixels: (0, 0, 900, 1440),
                density: 1.0,
                flags: 2,
            },
        ];
        let layout = Layout::parse(&layout_payload((2720, 1000), None, &displays)[2..]).unwrap();
        assert_eq!(
            layout.regions(),
            vec![
                (1, crate::Rect::new(1280, 100, 1440, 900)),
                (2, crate::Rect::new(0, 0, 1280, 800)),
            ]
        );
    }

    #[test]
    fn refuses_a_layout_that_does_not_hold_its_displays() {
        let payload = layout_payload((4860, 1846), None, &two_displays());
        assert!(Layout::parse(&payload[2..payload.len() - 1]).is_err());
        let mut none = payload[2..].to_vec();
        none[0x12..0x14].copy_from_slice(&0u16.to_be_bytes());
        assert!(Layout::parse(&none).is_err());
        let mut many = payload[2..].to_vec();
        many[0x12..0x14].copy_from_slice(&26u16.to_be_bytes());
        assert!(Layout::parse(&many).is_err());
    }

    #[test]
    fn leaves_out_a_display_it_cannot_use() {
        let mut displays = two_displays();
        displays[1].points = (0, 1470, 0, 3390);
        let layout = Layout::parse(&layout_payload((2940, 1846), None, &displays)[2..]).unwrap();
        assert_eq!(layout.displays.len(), 1);
        assert_eq!(layout.skipped_displays, 1);
        displays[1].points = (0, 1470, 1080, 3390);
        displays[1].density = 9.0;
        let layout = Layout::parse(&layout_payload((2940, 1846), None, &displays)[2..]).unwrap();
        assert_eq!((layout.displays[0].id, layout.skipped_displays), (1, 1));
        displays[0].density = f64::NAN;
        assert!(Layout::parse(&layout_payload((2940, 1846), None, &displays)[2..]).is_err());
    }

    #[test]
    fn reads_the_other_metadata() {
        let mut source = vec![0x00, 0x1f, 0x00, 0x01, 0, 0, 0, 1, 0x00, 0x17];
        source.extend_from_slice(b"com.apple.keylayout.ABC");
        let source = KeyboardSource::parse(&source[2..]).unwrap();
        assert_eq!(source.id, "com.apple.keylayout.ABC");
        assert!(source.secure_input);
        let keysyms = [
            0x00, 0x14, 0x00, 0x01, 0x00, 0x04, 0x10, 0x08, 0xfd, 0x00, 0x10, 0x08, 0xfd, 0x01,
            0x10, 0x08, 0xfd, 0x02, 0x10, 0x08, 0xfd, 0x03,
        ];
        assert_eq!(
            parse_vendor_keysyms(&keysyms[2..]).unwrap(),
            [0x1008fd00, 0x1008fd01, 0x1008fd02, 0x1008fd03]
        );
        let mut device = vec![0, 2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 8, 0, 2, 0, 2];
        device.extend_from_slice(b"Mac16,1\0a\0b\0");
        device.extend_from_slice(&(-5i32).to_be_bytes());
        let info = DeviceInfo::parse(&device).unwrap();
        assert_eq!(info.model, "Mac16,1");
        assert_eq!(
            (info.colour.as_str(), info.enclosure_colour.as_str()),
            ("a", "b")
        );
        assert_eq!(info.housing_colour, Some(-5));
        assert!(info.dynamic_drag);
        assert_eq!(
            DeviceInfo::parse(&device[..device.len() - 4])
                .unwrap()
                .housing_colour,
            None
        );
        let mut display_info = vec![0x0b, 0x7c, 0x07, 0x36, 0, 0, 0, 0, 0, 1];
        display_info.extend_from_slice(&[7; 0x1c]);
        let display_info = DisplayInfo::parse(&display_info).unwrap();
        assert_eq!((display_info.width, display_info.records.len()), (2940, 1));
        for code in 0..20 {
            assert_eq!(MiscStatus::from_code(code).code(), code);
        }
        assert_eq!(MiscStatus::from_code(4), MiscStatus::Heartbeat);
        assert_eq!(MiscStatus::from_code(17), MiscStatus::UserSessionChanged);
    }
}
