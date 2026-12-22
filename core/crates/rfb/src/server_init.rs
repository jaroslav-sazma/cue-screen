use crate::Error;
use crate::wire::Reader;

pub(crate) const HEADER_LEN: usize = 24;
pub(crate) const MAX_NAME_LEN: usize = 4096;
const EXTENSION_LEN: usize = 2 + 4 + 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelFormat {
    pub bits_per_pixel: u8,
    pub depth: u8,
    pub big_endian: bool,
    pub true_colour: bool,
    pub red_max: u16,
    pub green_max: u16,
    pub blue_max: u16,
    pub red_shift: u8,
    pub green_shift: u8,
    pub blue_shift: u8,
}

impl PixelFormat {
    pub fn parse(bytes: &[u8; 16]) -> Self {
        Self {
            bits_per_pixel: bytes[0],
            depth: bytes[1],
            big_endian: bytes[2] != 0,
            true_colour: bytes[3] != 0,
            red_max: u16::from_be_bytes([bytes[4], bytes[5]]),
            green_max: u16::from_be_bytes([bytes[6], bytes[7]]),
            blue_max: u16::from_be_bytes([bytes[8], bytes[9]]),
            red_shift: bytes[10],
            green_shift: bytes[11],
            blue_shift: bytes[12],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServerFlags(pub u32);

impl ServerFlags {
    pub fn observe_only(self) -> bool {
        self.0 & 0x01 != 0
    }

    pub fn control_privilege(self) -> bool {
        self.0 & 0x02 != 0
    }

    pub fn session_select_follows(self) -> bool {
        self.0 & 0x04 != 0
    }

    pub fn capture_disabled(self) -> bool {
        self.0 & 0x08 != 0
    }

    pub fn extended(self) -> bool {
        self.0 & 0x10 != 0
    }

    pub fn max_virtual_displays(self) -> u32 {
        self.0 >> 5
    }
}

// The client message types the Mac accepts, one bit each, most significant bit first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities(pub [u8; 16]);

impl Capabilities {
    pub fn accepts(&self, message_type: u8) -> bool {
        let index = usize::from(message_type / 8);
        index < self.0.len() && self.0[index] & (0x80 >> (message_type % 8)) != 0
    }

    pub fn accepted(&self) -> impl Iterator<Item = u8> + '_ {
        (0..=127u8).filter(|&t| self.accepts(t))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerInit {
    pub width: u16,
    pub height: u16,
    pub pixel_format: PixelFormat,
    pub flags: ServerFlags,
    pub capabilities: Capabilities,
    pub name: String,
}

impl ServerInit {
    pub fn parse(message: &[u8]) -> Result<Self, Error> {
        let mut reader = Reader::new(message);
        let width = reader.u16("ServerInit")?;
        let height = reader.u16("ServerInit")?;
        let pixel_format = PixelFormat::parse(&reader.array("ServerInit")?);
        let name_len = reader.u32("ServerInit")? as usize;
        if name_len > MAX_NAME_LEN {
            return Err(Error::protocol(format!(
                "ServerInit claims a {name_len}-byte name"
            )));
        }
        if name_len < EXTENSION_LEN {
            return Err(Error::protocol(
                "ServerInit is not the extended form the client asked for",
            ));
        }
        let mut field = Reader::new(reader.take(name_len, "ServerInit")?);
        if reader.remaining() != 0 {
            return Err(Error::protocol("ServerInit is longer than it claims"));
        }
        if field.u16("ServerInit")? != 0 {
            return Err(Error::protocol(
                "ServerInit is not the extended form the client asked for",
            ));
        }
        let flags = ServerFlags(field.u32("ServerInit")?);
        let capabilities = Capabilities(field.array("ServerInit")?);
        let name = String::from_utf8_lossy(field.rest()).into_owned();
        Ok(Self {
            width,
            height,
            pixel_format,
            flags,
            capabilities,
            name,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // A Mac at 2940×1846 whose capability bitmap is the one zDesk measured on macOS 26.
    pub(crate) fn sample(flags: u32) -> Vec<u8> {
        let mut message = vec![0x0b, 0x7c, 0x07, 0x36];
        message.extend_from_slice(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
        let name = "Studio Mac".as_bytes();
        message.extend_from_slice(&((22 + name.len()) as u32).to_be_bytes());
        message.extend_from_slice(&[0, 0]);
        message.extend_from_slice(&flags.to_be_bytes());
        message.extend_from_slice(&[
            0xbf, 0xf6, 0xe7, 0x2f, 0xec, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ]);
        message.extend_from_slice(name);
        message
    }

    #[test]
    fn parses_the_extended_form() {
        let init = ServerInit::parse(&sample(0x56)).unwrap();
        assert_eq!((init.width, init.height), (2940, 1846));
        assert_eq!(init.pixel_format.bits_per_pixel, 32);
        assert_eq!(init.pixel_format.depth, 24);
        assert!(init.pixel_format.true_colour);
        assert_eq!(init.pixel_format.red_shift, 16);
        assert_eq!(init.name, "Studio Mac");
        let flags = init.flags;
        assert!(!flags.observe_only());
        assert!(flags.control_privilege());
        assert!(flags.session_select_follows());
        assert!(!flags.capture_disabled());
        assert!(flags.extended());
        assert_eq!(flags.max_virtual_displays(), 2);
        let accepted: Vec<u8> = init.capabilities.accepted().collect();
        assert!(accepted.contains(&0x00));
        assert!(!accepted.contains(&0x01));
        for message_type in [0x10, 0x12, 0x15, 0x17, 0x1c, 0x1d, 0x21] {
            assert!(init.capabilities.accepts(message_type), "{message_type:#x}");
        }
        assert!(!init.capabilities.accepts(0x80));
        assert!(!init.capabilities.accepts(0xff));
    }

    #[test]
    fn refuses_a_plain_or_inconsistent_server_init() {
        let good = sample(0x12);
        assert!(ServerInit::parse(&good).is_ok());
        let mut plain = good[..20].to_vec();
        plain.extend_from_slice(&4u32.to_be_bytes());
        plain.extend_from_slice(b"name");
        assert!(ServerInit::parse(&plain).is_err());
        let mut not_extended = good.clone();
        not_extended[24] = 1;
        assert!(ServerInit::parse(&not_extended).is_err());
        assert!(ServerInit::parse(&good[..good.len() - 1]).is_err());
        let mut longer = good.clone();
        longer.push(0);
        assert!(ServerInit::parse(&longer).is_err());
        let mut huge = good[..20].to_vec();
        huge.extend_from_slice(&u32::MAX.to_be_bytes());
        assert!(ServerInit::parse(&huge).is_err());
    }
}
