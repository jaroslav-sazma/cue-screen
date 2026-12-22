use aes::Aes128;
use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::Error;
use crate::wire::be_u16;

const BLOCK: usize = 16;
const BODY_LEN: usize = 2;
const TRAILER: usize = 20;

pub const MAX_RECORD: usize = 65_520;
pub const MAX_RECORD_BODY: usize = MAX_RECORD - BODY_LEN - TRAILER;
const MIN_RECORD: usize = (BODY_LEN + TRAILER).div_ceil(BLOCK) * BLOCK;
pub(crate) const REKEY_LEN: usize = 4 + 2 * BLOCK;

pub(crate) type WrapKey = Zeroizing<[u8; BLOCK]>;

pub(crate) fn wrap_key(session_key: &[u8]) -> WrapKey {
    let digest = Zeroizing::new(<[u8; 32]>::from(Sha256::digest(session_key)));
    let mut key = Zeroizing::new([0u8; BLOCK]);
    key.copy_from_slice(&digest[..BLOCK]);
    key
}

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub(crate) struct Keys {
    pub key: [u8; BLOCK],
    pub iv: [u8; BLOCK],
}

pub(crate) fn unwrap_rekey(wrap: &WrapKey, body: &[u8; REKEY_LEN]) -> (u32, Keys) {
    let cipher = Aes128::new((&**wrap).into());
    let generation = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
    let mut keys = Keys {
        key: [0; BLOCK],
        iv: [0; BLOCK],
    };
    keys.key.copy_from_slice(&body[4..4 + BLOCK]);
    keys.iv.copy_from_slice(&body[4 + BLOCK..]);
    cipher.decrypt_block((&mut keys.key).into());
    cipher.decrypt_block((&mut keys.iv).into());
    (generation, keys)
}

pub(crate) fn encrypt_ecb(key: &WrapKey, data: &mut [u8]) {
    let cipher = Aes128::new((&**key).into());
    let (blocks, rest) = data.as_chunks_mut::<BLOCK>();
    debug_assert!(rest.is_empty());
    for block in blocks {
        cipher.encrypt_block(block.into());
    }
}

// Grows a buffer of plaintext without leaving a copy behind in the allocation it gives up.
pub(crate) fn reserve_zeroizing(buffer: &mut Vec<u8>, additional: usize) {
    if buffer.capacity() - buffer.len() >= additional {
        return;
    }
    let mut grown = Vec::with_capacity((buffer.len() + additional).max(2 * buffer.capacity()));
    grown.extend_from_slice(buffer);
    buffer.zeroize();
    *buffer = grown;
}

struct Direction {
    cipher: Aes128,
    chain: [u8; BLOCK],
    // The trailer counts records in 32 bits; None once every number has been used.
    seq: Option<u32>,
}

impl Direction {
    fn new(keys: &Keys) -> Self {
        Self {
            cipher: Aes128::new((&keys.key).into()),
            chain: keys.iv,
            seq: Some(0),
        }
    }

    fn trailer(&mut self, covered: &[u8]) -> Result<[u8; TRAILER], Error> {
        let seq = self.seq.ok_or(Error::RecordLimit)?;
        let mut digest = Sha1::new();
        digest.update(seq.to_be_bytes());
        digest.update(covered);
        self.seq = seq.checked_add(1);
        Ok(digest.finalize().into())
    }
}

impl Drop for Direction {
    fn drop(&mut self) {
        self.chain.zeroize();
    }
}

fn filler_len(body_len: usize) -> usize {
    (BLOCK - (BODY_LEN + body_len + TRAILER) % BLOCK) % BLOCK
}

pub(crate) struct Sealer(Direction);

impl Sealer {
    pub(crate) fn new(keys: &Keys) -> Self {
        Self(Direction::new(keys))
    }

    pub(crate) fn seal(&mut self, message: &[u8], out: &mut Vec<u8>) -> Result<(), Error> {
        let records = message.len().div_ceil(MAX_RECORD_BODY).max(1);
        reserve_zeroizing(
            out,
            message.len() + records * (2 + BODY_LEN + BLOCK + TRAILER),
        );
        let start = out.len();
        let mut rest = message;
        loop {
            let (body, after) = rest.split_at(rest.len().min(MAX_RECORD_BODY));
            if let Err(error) = self.seal_record(body, out) {
                out[start..].zeroize();
                out.truncate(start);
                return Err(error);
            }
            rest = after;
            if rest.is_empty() {
                return Ok(());
            }
        }
    }

    // Filler is zero: the sender may choose it, and zeros keep the framing reproducible.
    fn seal_record(&mut self, body: &[u8], out: &mut Vec<u8>) -> Result<(), Error> {
        let len = BODY_LEN + body.len() + filler_len(body.len()) + TRAILER;
        out.extend_from_slice(&u16::try_from(len).expect("record within u16").to_be_bytes());
        let start = out.len();
        out.extend_from_slice(
            &u16::try_from(body.len())
                .expect("body within u16")
                .to_be_bytes(),
        );
        out.extend_from_slice(body);
        out.resize(start + len - TRAILER, 0);
        let trailer = self.0.trailer(&out[start..])?;
        out.extend_from_slice(&trailer);
        let direction = &mut self.0;
        for block in out[start..].as_chunks_mut::<BLOCK>().0 {
            for (byte, chain) in block.iter_mut().zip(direction.chain) {
                *byte ^= chain;
            }
            direction.cipher.encrypt_block(block.into());
            direction.chain = *block;
        }
        Ok(())
    }
}

pub(crate) struct Opener {
    direction: Direction,
    pending: Vec<u8>,
}

impl Opener {
    pub(crate) fn new(keys: &Keys) -> Self {
        Self {
            direction: Direction::new(keys),
            pending: Vec::new(),
        }
    }

    pub(crate) fn open(&mut self, data: &[u8], plaintext: &mut Vec<u8>) -> Result<(), Error> {
        self.pending.extend_from_slice(data);
        reserve_zeroizing(plaintext, self.pending.len());
        let mut at = 0;
        let result = loop {
            let available = &self.pending[at..];
            if available.len() < 2 {
                break Ok(());
            }
            let len = usize::from(be_u16(available));
            if len < MIN_RECORD || len % BLOCK != 0 || len > MAX_RECORD {
                break Err(Error::protocol(format!(
                    "a record claims {len} bytes of ciphertext, not a multiple of {BLOCK} from \
                     {MIN_RECORD} to {MAX_RECORD}"
                )));
            }
            if available.len() < 2 + len {
                break Ok(());
            }
            let record = &mut self.pending[at + 2..at + 2 + len];
            if let Err(error) = open_record(&mut self.direction, record, plaintext) {
                break Err(error);
            }
            at += 2 + len;
        };
        if result.is_err() {
            self.pending.zeroize();
        } else {
            self.pending.drain(..at);
        }
        result
    }
}

fn open_record(
    direction: &mut Direction,
    record: &mut [u8],
    plaintext: &mut Vec<u8>,
) -> Result<(), Error> {
    for block in record.as_chunks_mut::<BLOCK>().0 {
        let ciphertext = *block;
        direction.cipher.decrypt_block(block.into());
        for (byte, chain) in block.iter_mut().zip(direction.chain) {
            *byte ^= chain;
        }
        direction.chain = ciphertext;
    }
    let covered = record.len() - TRAILER;
    let seq = direction.seq.ok_or(Error::RecordLimit)?;
    let expected = direction.trailer(&record[..covered])?;
    if !bool::from(expected.ct_eq(&record[covered..])) {
        return Err(Error::protocol(format!(
            "record {seq} failed its integrity check"
        )));
    }
    let body_len = usize::from(be_u16(record));
    if BODY_LEN + body_len > covered {
        return Err(Error::protocol(format!(
            "record {seq} claims a {body_len}-byte body in {} bytes",
            record.len()
        )));
    }
    plaintext.extend_from_slice(&record[BODY_LEN..BODY_LEN + body_len]);
    record.zeroize();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::srp::tests::vector;

    fn kat_keys() -> Keys {
        Keys {
            key: vector("rec_key").try_into().unwrap(),
            iv: vector("rec_iv").try_into().unwrap(),
        }
    }

    const MISC_STATUS: [u8; 8] = [0x14, 0, 0, 4, 0, 1, 0, 4];

    #[test]
    fn seals_records_as_an_independent_implementation_does() {
        let mut sealer = Sealer::new(&kat_keys());
        let mut wire = Vec::new();
        sealer.seal(&MISC_STATUS, &mut wire).unwrap();
        sealer.seal(&[], &mut wire).unwrap();
        sealer
            .seal(&(0..100).collect::<Vec<u8>>(), &mut wire)
            .unwrap();
        assert_eq!(wire, vector("rec_wire"));
    }

    #[test]
    fn opens_records_byte_by_byte_and_all_at_once() {
        let wire = vector("rec_wire");
        let mut expected = MISC_STATUS.to_vec();
        expected.extend(0..100u8);
        for chunk in [1, 7, wire.len()] {
            let mut opener = Opener::new(&kat_keys());
            let mut plaintext = Vec::new();
            for piece in wire.chunks(chunk) {
                opener.open(piece, &mut plaintext).unwrap();
            }
            assert_eq!(plaintext, expected);
            assert!(opener.pending.is_empty());
        }
    }

    #[test]
    fn splits_a_large_message_and_reassembles_it() {
        let message: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut wire = Vec::new();
        Sealer::new(&kat_keys()).seal(&message, &mut wire).unwrap();
        let mut lengths = Vec::new();
        let mut at = 0;
        while at < wire.len() {
            let len = usize::from(be_u16(&wire[at..]));
            assert!(len <= MAX_RECORD && len % BLOCK == 0);
            lengths.push(len);
            at += 2 + len;
        }
        assert_eq!(lengths.len(), message.len().div_ceil(MAX_RECORD_BODY));
        assert_eq!(lengths[0], MAX_RECORD);
        let mut plaintext = Vec::new();
        Opener::new(&kat_keys())
            .open(&wire, &mut plaintext)
            .unwrap();
        assert_eq!(plaintext, message);
    }

    #[test]
    fn refuses_a_tampered_or_replayed_record() {
        let wire = vector("rec_wire");
        for position in [2, 17, 33] {
            let mut tampered = wire.clone();
            tampered[position] ^= 0x01;
            let mut plaintext = Vec::new();
            let result = Opener::new(&kat_keys()).open(&tampered, &mut plaintext);
            assert!(matches!(result, Err(Error::Protocol(_))), "byte {position}");
        }
        let first = 2 + usize::from(be_u16(&wire));
        let mut replayed = wire[..first].to_vec();
        replayed.extend_from_slice(&wire[..first]);
        let mut plaintext = Vec::new();
        let result = Opener::new(&kat_keys()).open(&replayed, &mut plaintext);
        assert!(matches!(result, Err(Error::Protocol(_))));
        assert_eq!(plaintext, MISC_STATUS);
    }

    #[test]
    fn a_failed_record_leaves_no_plaintext_behind() {
        let mut wire = vector("rec_wire");
        let first = 2 + usize::from(be_u16(&wire));
        wire[first + 20] ^= 1;
        let mut opener = Opener::new(&kat_keys());
        let mut plaintext = Vec::new();
        assert!(opener.open(&wire, &mut plaintext).is_err());
        assert_eq!(plaintext, MISC_STATUS);
        assert!(opener.pending.is_empty());
    }

    #[test]
    fn stops_after_two_to_the_32_records() {
        let mut sealer = Sealer::new(&kat_keys());
        let mut opener = Opener::new(&kat_keys());
        sealer.0.seq = Some(u32::MAX);
        opener.direction.seq = Some(u32::MAX);
        let mut wire = Vec::new();
        sealer.seal(&[1], &mut wire).unwrap();
        let sealed = wire.len();
        assert!(matches!(
            sealer.seal(&[2], &mut wire),
            Err(Error::RecordLimit)
        ));
        assert_eq!(wire.len(), sealed);
        let mut plaintext = Vec::new();
        opener.open(&wire, &mut plaintext).unwrap();
        assert_eq!(plaintext, [1]);
        let mut fresh = Sealer::new(&kat_keys());
        let mut more = Vec::new();
        fresh.seal(&[3], &mut more).unwrap();
        assert!(matches!(
            opener.open(&more, &mut plaintext),
            Err(Error::RecordLimit)
        ));
    }

    #[test]
    fn grows_plaintext_without_losing_it() {
        let mut buffer = vec![1, 2, 3];
        reserve_zeroizing(&mut buffer, 1000);
        assert_eq!(buffer, [1, 2, 3]);
        assert!(buffer.capacity() >= 1003);
    }

    #[test]
    fn refuses_impossible_record_lengths() {
        for len in [0u16, 16, 31, 33, 65_521, 65_535] {
            let mut wire = len.to_be_bytes().to_vec();
            wire.resize(2 + usize::from(len), 0);
            let mut plaintext = Vec::new();
            let result = Opener::new(&kat_keys()).open(&wire, &mut plaintext);
            assert!(matches!(result, Err(Error::Protocol(_))), "length {len}");
        }
    }

    #[test]
    fn unwraps_a_rekey_as_an_independent_implementation_wraps_it() {
        let wrap = wrap_key(&vector("srp_K"));
        assert_eq!(wrap.as_slice(), vector("srp_wrap").as_slice());
        let body: [u8; REKEY_LEN] = vector("rekey_body").try_into().unwrap();
        let (generation, keys) = unwrap_rekey(&wrap, &body);
        assert_eq!(generation, 1);
        assert_eq!(keys.key.as_slice(), vector("rec_key").as_slice());
        assert_eq!(keys.iv.as_slice(), vector("rec_iv").as_slice());
    }
}
