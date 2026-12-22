pub const PROTOCOL_VERSION: &[u8; 12] = b"RFB 003.889\n";

pub const SECURITY_RSA_SRP: u8 = 33;
pub const SECURITY_SRP: u8 = 36;

// Shared, with the extended ServerInit (0x80) and a session-select prompt when one is due (0x40).
pub const CLIENT_INIT: u8 = 0xc1;

pub const SERVER_FRAMEBUFFER_UPDATE: u8 = 0x00;
pub const SERVER_BELL: u8 = 0x02;
pub const SERVER_MISC_STATUS: u8 = 0x14;

pub const ENCODING_REKEY: i32 = 0x44f;

// Apple's viewer 6.1.0 on macOS 26.6.2 as zDesk measured it; the 32 bytes at the end say which
// server messages the viewer takes. A body of any other size makes the Mac swallow the next
// message and hang.
pub const VIEWER_INFO: [u8; 66] = [
    0x21, 0x00, 0x00, 0x3e, // type, pad, length of what follows
    0x00, 0x01, // version
    0x00, 0x00, 0x00, 0x02, // application: Screen Sharing
    0x00, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, // 6.1.0
    0x00, 0x00, 0x00, 0x1a, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0x02, // 26.6.2
    0xb0, 0x00, 0x0c, 0x03, 0x90, 0x00, 0x00, 0x00, 0x00, 0x00, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

pub const SET_MODE_CONTROL: [u8; 4] = [0x0a, 0x00, 0x00, 0x01];

pub const AUTO_PASTEBOARD_START: [u8; 8] = [0x15, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00];

// Command 1, asking for new keys by method 1 (AES-128); the Mac answers with the rekey.
pub const SET_ENCRYPTION_REKEY: [u8; 12] = [
    0x12, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
];

// Command 2 with 1: the Mac decrypts what it receives from here on. It does not stop encryption.
pub const SET_ENCRYPTION_INBOUND: [u8; 8] = [0x12, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x00];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewer_info_is_66_bytes_with_the_measured_numbers() {
        assert_eq!(
            usize::from(u16::from_be_bytes([VIEWER_INFO[2], VIEWER_INFO[3]])),
            66 - 4
        );
        let word = |at: usize| u32::from_be_bytes(VIEWER_INFO[at..at + 4].try_into().unwrap());
        assert_eq!(word(6), 2);
        assert_eq!((word(10), word(14), word(18)), (6, 1, 0));
        assert_eq!((word(22), word(26), word(30)), (26, 6, 2));
        let bitmap = &VIEWER_INFO[34..];
        // Bits 20 and 21, most significant first: MiscStatus and accessibility messages.
        assert_eq!(bitmap[2] & 0x0c, 0x0c);
    }
}
