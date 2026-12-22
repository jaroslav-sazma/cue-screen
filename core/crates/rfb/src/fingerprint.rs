use std::fmt;
use std::str::FromStr;

use sha2::{Digest, Sha256};

use crate::Error;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint([u8; 32]);

impl Fingerprint {
    pub fn of_der(der: &[u8]) -> Self {
        Self(Sha256::digest(der).into())
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl From<[u8; 32]> for Fingerprint {
    fn from(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SHA256:")?;
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Fingerprint {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Error> {
        const INVALID: Error =
            Error::InvalidInput("a key fingerprint is SHA256: and 64 hex digits");
        let hex = text.strip_prefix("SHA256:").ok_or(INVALID)?;
        if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(INVALID);
        }
        let digit = |b: u8| (b as char).to_digit(16).expect("checked above") as u8;
        let mut bytes = [0u8; 32];
        for (byte, &[high, low]) in bytes.iter_mut().zip(hex.as_bytes().as_chunks::<2>().0) {
            *byte = digit(high) << 4 | digit(low);
        }
        Ok(Self(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_the_sha256_of_the_der_and_round_trips_through_text() {
        let fingerprint = Fingerprint::of_der(b"abc");
        let text = fingerprint.to_string();
        assert_eq!(
            text,
            "SHA256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(text.parse::<Fingerprint>().unwrap(), fingerprint);
        assert!("ba7816bf".parse::<Fingerprint>().is_err());
        assert!("SHA256:zz".parse::<Fingerprint>().is_err());
        assert!(
            format!("SHA256:{}", "g".repeat(64))
                .parse::<Fingerprint>()
                .is_err()
        );
        assert!(
            format!("SHA256:{}", "+f".repeat(32))
                .parse::<Fingerprint>()
                .is_err()
        );
        assert!(
            format!("SHA256:{}", "AB".repeat(32))
                .parse::<Fingerprint>()
                .is_ok()
        );
        assert!(
            format!("SHA256:{}", "é".repeat(32))
                .parse::<Fingerprint>()
                .is_err()
        );
    }
}
