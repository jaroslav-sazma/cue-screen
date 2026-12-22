use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use aes::Aes128;
use aes::cipher::{BlockCipherEncrypt, KeyInit};
use zeroize::Zeroize;

use crate::Error;
use crate::messages::ENCODING_REKEY;
use crate::record::{Keys, Opener, Sealer};

// The most decrypted plaintext held for the caller; a raw 6K frame fits.
pub const MAX_PLAINTEXT: usize = 128 << 20;

// The record layer once it is up: every message in both directions travels in its records. The
// plaintext of received records is one stream, since a server message may span records.
pub struct Session {
    reader: SessionReader,
    writer: SessionWriter,
}

// What the Mac sent, decrypted; held by the thread that reads the socket.
pub struct SessionReader {
    opener: Opener,
    plaintext: Vec<u8>,
    consumed: usize,
    failed: Arc<AtomicBool>,
}

// What goes to the Mac, sealed; held by the thread that sends.
pub struct SessionWriter {
    sealer: Sealer,
    input: InputCipher,
    failed: Arc<AtomicBool>,
}

// The Mac decrypts the block of an encrypted input event (0x10) in ECB under the key of the
// record layer, which its one rekey delivered.
#[derive(Clone)]
pub struct InputCipher(Aes128);

impl InputCipher {
    pub(crate) fn encrypt_block(&self, block: &mut [u8; 16]) {
        self.0.encrypt_block(block.into());
    }
}

impl fmt::Debug for InputCipher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InputCipher").finish_non_exhaustive()
    }
}

impl Session {
    pub(crate) fn new(keys: &Keys) -> Self {
        let failed = Arc::new(AtomicBool::new(false));
        Self {
            reader: SessionReader {
                opener: Opener::new(keys),
                plaintext: Vec::new(),
                consumed: 0,
                failed: Arc::clone(&failed),
            },
            writer: SessionWriter {
                sealer: Sealer::new(keys),
                input: InputCipher(Aes128::new((&keys.key).into())),
                failed,
            },
        }
    }

    // A failure on either side ends both: neither direction can be trusted after it.
    pub fn split(self) -> (SessionReader, SessionWriter) {
        (self.reader, self.writer)
    }

    pub fn encrypt_message(&mut self, message: &[u8]) -> Result<Vec<u8>, Error> {
        self.writer.encrypt_message(message)
    }

    pub fn encrypt_message_into(&mut self, message: &[u8], out: &mut Vec<u8>) -> Result<(), Error> {
        self.writer.encrypt_message_into(message, out)
    }

    pub fn input_cipher(&self) -> &InputCipher {
        self.writer.input_cipher()
    }

    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<(), Error> {
        self.reader.decrypt(ciphertext)
    }

    pub fn plaintext(&self) -> &[u8] {
        self.reader.plaintext()
    }

    pub fn consume(&mut self, len: usize) -> Result<(), Error> {
        self.reader.consume(len)
    }

    pub fn check_rectangle_encoding(&self, encoding: i32) -> Result<(), Error> {
        self.reader.check_rectangle_encoding(encoding)
    }

    pub fn is_failed(&self) -> bool {
        self.reader.is_failed()
    }
}

impl SessionReader {
    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<(), Error> {
        if self.is_failed() {
            return Err(Error::Failed);
        }
        self.compact();
        let result = self
            .opener
            .open(ciphertext, &mut self.plaintext)
            .and_then(|()| {
                if self.plaintext.len() > MAX_PLAINTEXT {
                    return Err(Error::protocol(format!(
                        "more than {MAX_PLAINTEXT} bytes of the Mac's messages wait to be consumed"
                    )));
                }
                Ok(())
            });
        result.inspect_err(|_| self.fail())
    }

    pub fn plaintext(&self) -> &[u8] {
        &self.plaintext[self.consumed..]
    }

    pub fn consume(&mut self, len: usize) -> Result<(), Error> {
        if len > self.plaintext.len() - self.consumed {
            return Err(Error::InvalidInput("consumed more than was decrypted"));
        }
        self.consumed += len;
        Ok(())
    }

    // The Mac rekeys only when asked, and this client asks once, during the handshake. Records
    // already sealed under the old keys would fail the Mac's check, so a later rekey ends the
    // session. `MessageSplitter` passes every rectangle's encoding through here.
    pub fn check_rectangle_encoding(&self, encoding: i32) -> Result<(), Error> {
        if encoding == ENCODING_REKEY {
            self.fail();
            return Err(Error::UnrequestedRekey);
        }
        Ok(())
    }

    pub fn is_failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }

    pub(crate) fn fail(&self) {
        self.failed.store(true, Ordering::Release);
    }

    fn compact(&mut self) {
        if self.consumed == 0 {
            return;
        }
        let kept = self.plaintext.len() - self.consumed;
        self.plaintext.copy_within(self.consumed.., 0);
        self.plaintext[kept..].zeroize();
        self.plaintext.truncate(kept);
        self.consumed = 0;
    }
}

impl Drop for SessionReader {
    fn drop(&mut self) {
        self.plaintext.zeroize();
    }
}

impl SessionWriter {
    pub fn encrypt_message(&mut self, message: &[u8]) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        self.encrypt_message_into(message, &mut out)?;
        Ok(out)
    }

    pub fn encrypt_message_into(&mut self, message: &[u8], out: &mut Vec<u8>) -> Result<(), Error> {
        if self.is_failed() {
            return Err(Error::Failed);
        }
        self.sealer
            .seal(message, out)
            .inspect_err(|_| self.failed.store(true, Ordering::Release))
    }

    pub fn input_cipher(&self) -> &InputCipher {
        &self.input
    }

    pub fn is_failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Keys {
        Keys {
            key: [3; 16],
            iv: [9; 16],
        }
    }

    #[test]
    fn hands_out_plaintext_across_records_and_calls() {
        let mut mac = Session::new(&keys());
        let mut viewer = Session::new(&keys());
        let mut wire = mac.encrypt_message(&[1, 2, 3]).unwrap();
        wire.extend(mac.encrypt_message(&[4, 5]).unwrap());
        viewer.decrypt(&wire[..10]).unwrap();
        assert!(viewer.plaintext().is_empty());
        viewer.decrypt(&wire[10..]).unwrap();
        assert_eq!(viewer.plaintext(), &[1, 2, 3, 4, 5]);
        viewer.consume(4).unwrap();
        assert_eq!(viewer.plaintext(), &[5]);
        assert!(viewer.consume(2).is_err());
        viewer.decrypt(&mac.encrypt_message(&[6]).unwrap()).unwrap();
        assert_eq!(viewer.plaintext(), &[5, 6]);
    }

    #[test]
    fn an_unrequested_rekey_ends_the_session() {
        let mut session = Session::new(&keys());
        assert!(session.check_rectangle_encoding(0).is_ok());
        assert!(session.check_rectangle_encoding(-239).is_ok());
        assert!(!session.is_failed());
        assert!(matches!(
            session.check_rectangle_encoding(0x44f),
            Err(Error::UnrequestedRekey)
        ));
        assert!(session.is_failed());
        assert!(matches!(session.decrypt(&[0, 32]), Err(Error::Failed)));
        assert!(matches!(session.encrypt_message(&[1]), Err(Error::Failed)));
    }

    #[test]
    fn a_failed_record_ends_the_session() {
        let mut mac = Session::new(&keys());
        let mut session = Session::new(&keys());
        let mut wire = mac.encrypt_message(&[1]).unwrap();
        wire[5] ^= 1;
        assert!(matches!(session.decrypt(&wire), Err(Error::Protocol(_))));
        assert!(matches!(session.decrypt(&[]), Err(Error::Failed)));
    }

    #[test]
    fn the_halves_of_a_split_session_fail_together() {
        let mut mac = Session::new(&keys());
        let (mut reader, mut writer) = Session::new(&keys()).split();
        reader.decrypt(&mac.encrypt_message(&[7]).unwrap()).unwrap();
        assert_eq!(reader.plaintext(), &[7]);
        let sealed = writer.encrypt_message(&[8]).unwrap();
        let mut back = Session::new(&keys());
        back.decrypt(&sealed).unwrap();
        assert_eq!(back.plaintext(), &[8]);
        assert!(reader.check_rectangle_encoding(0x44f).is_err());
        assert!(writer.is_failed());
        assert!(matches!(writer.encrypt_message(&[9]), Err(Error::Failed)));
    }

    #[test]
    fn the_input_cipher_is_the_record_key_in_ecb() {
        let session = Session::new(&keys());
        let mut block = [0u8; 16];
        session.input_cipher().encrypt_block(&mut block);
        let mut expected = [0u8; 16];
        Aes128::new((&[3u8; 16]).into()).encrypt_block((&mut expected).into());
        assert_eq!(block, expected);
    }
}
