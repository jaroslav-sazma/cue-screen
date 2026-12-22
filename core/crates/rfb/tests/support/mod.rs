#![allow(dead_code)]

use std::convert::Infallible;
use std::sync::OnceLock;

use aes::Aes128;
use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use crypto_bigint::modular::{FixedMontyForm, FixedMontyParams};
use crypto_bigint::{Odd, U512, U4096};
use cue_rfb::{Config, Connector, Credentials, Output, Progress, Session, SessionChoice};
use rand_core::{TryCryptoRng, TryRng};
use rsa::pkcs8::EncodePublicKey;
use rsa::{Pkcs1v15Encrypt, PrivateKey};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use zeroize::Zeroizing;

pub fn vector(name: &str) -> Vec<u8> {
    let line = include_str!("../../testdata/kat.txt")
        .lines()
        .find(|line| line.split(' ').next() == Some(name))
        .unwrap_or_else(|| panic!("no vector {name}"));
    hex::decode(line.split(' ').nth(1).unwrap()).unwrap()
}

pub const USER: &str = "alice";

// What a Mac on macOS 27 sent: the acknowledgement of a request for a session of one's own, and
// the answer to a proof made with a wrong password.
pub fn live_acknowledgement() -> Vec<u8> {
    let mut ack = vec![0x00, 0x50, 0x00, 0x01];
    ack.resize(82, 0);
    ack
}
pub const LIVE_WRONG_PASSWORD: [u8; 10] = [0, 0, 0, 6, 0, 0, 0, 2, 0, 0];
pub const OPTIONS: &[u8] =
    b"mda=SHA-512,replay_detection,conf+int=ChaCha20-Poly1305,kdf=SALTED-SHA512-PBKDF2";

// Deterministic, and no stronger than a test needs: SHA-256 over a seed and a counter.
pub struct TestRng {
    seed: u64,
    counter: u64,
}

impl TestRng {
    pub fn new(seed: u64) -> Self {
        Self { seed, counter: 0 }
    }

    pub fn below(&mut self, bound: usize) -> usize {
        (self.try_next_u64().unwrap() % bound as u64) as usize
    }

    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        let mut out = vec![0; len];
        self.try_fill_bytes(&mut out).unwrap();
        out
    }

    // A valid message with bits flipped, cut short, a length-like field set to an edge value, or
    // bytes inserted or removed.
    pub fn mutate(&mut self, valid: &[u8]) -> Vec<u8> {
        let mut out = valid.to_vec();
        if out.is_empty() {
            let len = 1 + self.below(8);
            return self.bytes(len);
        }
        match self.below(5) {
            0 => {
                for _ in 0..1 + self.below(3) {
                    let at = self.below(out.len());
                    out[at] ^= 1 << self.below(8);
                }
            }
            1 => out.truncate(self.below(out.len())),
            2 => {
                let width = [1, 2, 4][self.below(3)].min(out.len());
                let span = if self.below(2) == 0 {
                    out.len().min(24)
                } else {
                    out.len()
                };
                let at = self.below(span.saturating_sub(width) + 1);
                let value = [0u32, 1, 0x7f, 0x80, 0xff, 0xffff, u32::MAX][self.below(7)];
                out[at..at + width].copy_from_slice(&value.to_be_bytes()[4 - width..]);
            }
            3 => {
                let at = self.below(out.len() + 1);
                let len = 1 + self.below(16);
                let extra = self.bytes(len);
                out.splice(at..at, extra);
            }
            _ => {
                let at = self.below(out.len());
                let len = 1 + self.below((out.len() - at).min(16));
                out.drain(at..at + len);
            }
        }
        out
    }
}

impl TryRng for TestRng {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        Ok(self.try_next_u64()? as u32)
    }

    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        let mut bytes = [0u8; 8];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Infallible> {
        for chunk in dst.chunks_mut(32) {
            let mut digest = Sha256::new();
            digest.update(self.seed.to_le_bytes());
            digest.update(self.counter.to_le_bytes());
            self.counter += 1;
            chunk.copy_from_slice(&digest.finalize()[..chunk.len()]);
        }
        Ok(())
    }
}

impl TryCryptoRng for TestRng {}

pub fn connector(session: SessionChoice, seed: u64) -> Connector<TestRng> {
    let password = String::from_utf8(vector("srp_password")).unwrap();
    let config = Config {
        credentials: Credentials::new(USER, Zeroizing::new(password)),
        session,
        pinned_key: None,
    };
    Connector::new(config, TestRng::new(seed)).unwrap()
}

pub fn drain(connector: &mut Connector<TestRng>) -> Vec<Output> {
    std::iter::from_fn(|| connector.poll_output()).collect()
}

pub fn be32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap())
}

type Monty = FixedMontyForm<{ U4096::LIMBS }>;

fn monty(bytes: &[u8]) -> Monty {
    let mut padded = [0u8; 512];
    padded[512 - bytes.len()..].copy_from_slice(bytes);
    static PARAMS: OnceLock<FixedMontyParams<{ U4096::LIMBS }>> = OnceLock::new();
    let params = PARAMS.get_or_init(|| {
        FixedMontyParams::new_vartime(Odd::new(U4096::from_be_slice(&vector("srp_N"))).unwrap())
    });
    Monty::new(&U4096::from_be_slice(&padded), params)
}

fn sha512(parts: &[&[u8]]) -> [u8; 64] {
    let mut digest = Sha512::new();
    for part in parts {
        digest.update(part);
    }
    digest.finalize().into()
}

// The Mac's side of the handshake, as the references describe it, with the account from the
// known-answer vectors.
pub struct FakeMac {
    key: &'static PrivateKey,
    pub session_key: Option<[u8; 64]>,
}

fn private_key() -> &'static PrivateKey {
    static KEY: OnceLock<PrivateKey> = OnceLock::new();
    KEY.get_or_init(|| PrivateKey::new(&mut TestRng::new(0x5eed), 2048).unwrap())
}

impl FakeMac {
    pub fn new() -> Self {
        Self {
            key: private_key(),
            session_key: None,
        }
    }

    pub fn der(&self) -> Vec<u8> {
        self.key
            .to_public_key()
            .to_public_key_der()
            .unwrap()
            .as_bytes()
            .to_vec()
    }

    pub fn key_answer(&self) -> Vec<u8> {
        let der = self.der();
        let mut out = ((der.len() + 7) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(&[0, 1]);
        out.extend_from_slice(&(der.len() as u32).to_be_bytes());
        out.extend_from_slice(&der);
        out.push(0);
        out
    }

    pub fn identity(&self, envelope: &[u8]) -> String {
        assert_eq!(be32(envelope), 650);
        assert_eq!(
            &envelope[4..14],
            &[1, 0, b'R', b'S', b'A', b'1', 0, 2, 1, 0]
        );
        assert!(envelope[270..].iter().all(|&b| b == 0));
        assert_eq!(envelope.len(), 654);
        let message = self
            .key
            .decrypt(Pkcs1v15Encrypt, &envelope[14..270])
            .unwrap();
        let len = be32(&message) as usize;
        assert_eq!(message.len(), 4 + len);
        assert_eq!(&message[4..6], &[0, 0]);
        let name_len = u16::from_be_bytes([message[6], message[7]]) as usize;
        assert_eq!(&message[8 + name_len..], &[0, 0, 0]);
        String::from_utf8(message[8..8 + name_len].to_vec()).unwrap()
    }

    pub fn challenge_with(&self, iterations: u64, modulus: &[u8]) -> Vec<u8> {
        let salt = vector("srp_salt");
        let b = vector("srp_B");
        let mut payload = vec![0u8];
        payload.extend_from_slice(&(modulus.len() as u16).to_be_bytes());
        payload.extend_from_slice(modulus);
        payload.extend_from_slice(&[0, 1, 5, salt.len() as u8]);
        payload.extend_from_slice(&salt);
        payload.extend_from_slice(&(b.len() as u16).to_be_bytes());
        payload.extend_from_slice(&b);
        payload.extend_from_slice(&iterations.to_be_bytes());
        payload.extend_from_slice(&(OPTIONS.len() as u16).to_be_bytes());
        payload.extend_from_slice(OPTIONS);
        srp_message(&payload)
    }

    pub fn challenge(&self) -> Vec<u8> {
        self.challenge_with(1000, &vector("srp_N"))
    }

    // Checks the client's proof against the verifier and answers with M2.
    pub fn proof(&mut self, envelope: &[u8]) -> Result<Vec<u8>, &'static str> {
        assert_eq!(be32(envelope) as usize, envelope.len() - 4);
        assert_eq!(&envelope[4..12], &[1, 0, b'R', b'S', b'A', b'1', 0, 2]);
        let outer = u16::from_be_bytes([envelope[12], envelope[13]]) as usize;
        let inner = be32(&envelope[14..]) as usize;
        assert_eq!(outer, inner + 4);
        assert_eq!(envelope.len(), 18 + inner + 384);
        assert!(envelope[18 + inner..].iter().all(|&b| b == 0));
        let message = &envelope[18..18 + inner];
        assert_eq!(&message[..2], &[2, 0]);
        let a = &message[2..514];
        assert_eq!(message[514], 64);
        let m1 = &message[515..579];
        assert_eq!(&message[579..581], &(OPTIONS.len() as u16).to_be_bytes());
        assert_eq!(&message[581..581 + OPTIONS.len()], OPTIONS);
        assert_eq!(message[581 + OPTIONS.len()], 16);
        assert_eq!(message.len(), 581 + OPTIONS.len() + 17);

        let b_public = vector("srp_B");
        let u = sha512(&[a, &b_public]);
        let v = monty(&vector("srp_verifier"));
        let base = monty(a) * v.pow(&U512::from_be_slice(&u));
        let shared = base.pow(&U512::from_be_slice(&vector("srp_b")));
        let k = sha512(&[&shared.retrieve().to_be_bytes()]);
        let n = vector("srp_N");
        let (hn, hg) = (sha512(&[&n]), sha512(&[&pad(&[5])]));
        let group: Vec<u8> = hn.iter().zip(hg).map(|(n, g)| n ^ g).collect();
        let expected = sha512(&[
            &group,
            &sha512(&[b""]),
            &vector("srp_salt"),
            a,
            &b_public,
            &k,
        ]);
        if expected.as_slice() != m1 {
            return Err("M1 does not verify");
        }
        self.session_key = Some(k);
        let m2 = sha512(&[a, m1, &k]);
        let mut payload = vec![64];
        payload.extend_from_slice(&m2);
        payload.push(16);
        payload.extend_from_slice(&[0x5a; 16]);
        payload.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        Ok(srp_message(&payload))
    }

    pub fn wrap_key(&self) -> [u8; 16] {
        let digest = Sha256::digest(self.session_key.expect("logged in"));
        digest[..16].try_into().unwrap()
    }

    // A one-rectangle FramebufferUpdate with the record keys of the known-answer vectors, laid
    // out as a Mac on macOS 27 sent it: no position, no size, generation 1.
    pub fn rekey(&self) -> Vec<u8> {
        self.rekey_with([0; 8], 1)
    }

    pub fn rekey_with(&self, rectangle: [u8; 8], generation: u32) -> Vec<u8> {
        let cipher = Aes128::new(&self.wrap_key().into());
        let mut key: [u8; 16] = vector("rec_key").try_into().unwrap();
        let mut iv: [u8; 16] = vector("rec_iv").try_into().unwrap();
        cipher.encrypt_block((&mut key).into());
        cipher.encrypt_block((&mut iv).into());
        let mut out = vec![0, 0, 0, 1];
        out.extend_from_slice(&rectangle);
        out.extend_from_slice(&[0, 0, 0x04, 0x4f]);
        out.extend_from_slice(&generation.to_be_bytes());
        out.extend_from_slice(&key);
        out.extend_from_slice(&iv);
        out
    }

    pub fn decrypt_session_field(&self, field: &[u8]) -> Vec<u8> {
        let cipher = Aes128::new(&self.wrap_key().into());
        let mut out = field.to_vec();
        for block in out.as_chunks_mut::<16>().0 {
            cipher.decrypt_block(block.into());
        }
        let end = out.iter().position(|&b| b == 0).unwrap_or(out.len());
        out.truncate(end);
        out
    }
}

fn pad(bytes: &[u8]) -> [u8; 512] {
    let mut out = [0u8; 512];
    out[512 - bytes.len()..].copy_from_slice(bytes);
    out
}

fn srp_message(payload: &[u8]) -> Vec<u8> {
    let mut body = 2u32.to_be_bytes().to_vec();
    body.extend_from_slice(&((payload.len() + 4) as u16).to_be_bytes());
    body.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    body.extend_from_slice(payload);
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(&body);
    out
}

pub fn server_init(flags: u32) -> Vec<u8> {
    let mut message = vec![0x0b, 0x7c, 0x07, 0x36];
    message.extend_from_slice(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
    let name = b"Studio Mac";
    message.extend_from_slice(&((22 + name.len()) as u32).to_be_bytes());
    message.extend_from_slice(&[0, 0]);
    message.extend_from_slice(&flags.to_be_bytes());
    message.extend_from_slice(&[
        0xbf, 0xf6, 0xe7, 0x2f, 0xec, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]);
    message.extend_from_slice(name);
    message
}

pub fn prompt(flags: u32, console_user: &str) -> Vec<u8> {
    let mut prompt = vec![0u8; 76];
    prompt[..4].copy_from_slice(&[0x00, 0x4a, 0x00, 0x01]);
    prompt[4..8].copy_from_slice(&flags.to_be_bytes());
    prompt[12..12 + console_user.len()].copy_from_slice(console_user.as_bytes());
    prompt
}

// A session with the Mac of the known-answer vectors, logged in to the console user's session.
pub fn establish(seed: u64) -> (Session, FakeMac) {
    let mut mac = FakeMac::new();
    let mut c = connector(SessionChoice::OwnSession, seed);
    c.feed(b"RFB 003.889\n").unwrap();
    c.feed(&[2, 33, 36]).unwrap();
    drain(&mut c);
    c.feed(&mac.key_answer()).unwrap();
    drain(&mut c);
    c.feed(&mac.challenge()).unwrap();
    let proof = drain(&mut c);
    let answer = mac.proof(&proof[0].bytes).unwrap();
    c.feed(&answer).unwrap();
    c.feed(&[0, 0, 0, 0]).unwrap();
    c.feed(&server_init(0x52)).unwrap();
    assert_eq!(c.feed(&mac.rekey()).unwrap(), Progress::Established);
    drain(&mut c);
    (c.finish().unwrap(), mac)
}

// One direction of the Mac's record layer, written from the description rather than the crate:
// u16 length, then AES-128-CBC over u16 body length, body, zero filler and SHA-1 of the sequence
// number and all that precedes it.
pub struct MacRecords {
    cipher: Aes128,
    chain: [u8; 16],
    seq: u32,
    pending: Vec<u8>,
}

impl MacRecords {
    pub fn new() -> Self {
        Self {
            cipher: {
                let key: [u8; 16] = vector("rec_key").try_into().unwrap();
                Aes128::new(&key.into())
            },
            chain: vector("rec_iv").try_into().unwrap(),
            seq: 0,
            pending: Vec::new(),
        }
    }

    pub fn seal(&mut self, message: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for body in message.chunks(1000) {
            let mut plain = (body.len() as u16).to_be_bytes().to_vec();
            plain.extend_from_slice(body);
            while !(plain.len() + 20).is_multiple_of(16) {
                plain.push(0);
            }
            let mut digest = Sha1::new();
            digest.update(self.seq.to_be_bytes());
            digest.update(&plain);
            plain.extend_from_slice(&digest.finalize());
            self.seq += 1;
            out.extend_from_slice(&(plain.len() as u16).to_be_bytes());
            for block in plain.as_chunks_mut::<16>().0 {
                for (byte, chain) in block.iter_mut().zip(self.chain) {
                    *byte ^= chain;
                }
                self.cipher.encrypt_block(block.into());
                self.chain = *block;
                out.extend_from_slice(block);
            }
        }
        out
    }

    // The plaintext of every whole record in `wire`, checked.
    pub fn open(&mut self, wire: &[u8]) -> Vec<u8> {
        self.pending.extend_from_slice(wire);
        let mut out = Vec::new();
        while self.pending.len() >= 2 {
            let len = u16::from_be_bytes([self.pending[0], self.pending[1]]) as usize;
            if self.pending.len() < 2 + len {
                break;
            }
            let mut record: Vec<u8> = self.pending.drain(..2 + len).skip(2).collect();
            for block in record.as_chunks_mut::<16>().0 {
                let ciphertext = *block;
                self.cipher.decrypt_block(block.into());
                for (byte, chain) in block.iter_mut().zip(self.chain) {
                    *byte ^= chain;
                }
                self.chain = ciphertext;
            }
            let (covered, trailer) = record.split_at(record.len() - 20);
            let mut digest = Sha1::new();
            digest.update(self.seq.to_be_bytes());
            digest.update(covered);
            assert_eq!(digest.finalize().as_slice(), trailer, "record {}", self.seq);
            self.seq += 1;
            let body_len = u16::from_be_bytes([covered[0], covered[1]]) as usize;
            out.extend_from_slice(&covered[2..2 + body_len]);
        }
        out
    }

    pub fn decrypt_input_block(&self, block: &[u8]) -> [u8; 16] {
        let mut block: [u8; 16] = block.try_into().unwrap();
        self.cipher.decrypt_block((&mut block).into());
        block
    }
}
