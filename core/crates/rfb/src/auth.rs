use rand_core::CryptoRng;
use rsa::pkcs8::DecodePublicKey;
use rsa::traits::PublicKeyParts;
use rsa::{Pkcs1v15Encrypt, PublicKey};

use crate::wire::{Reader, put_u8, put_u16, put_u32};
use crate::{Error, srp};

const ENVELOPE_VERSION: [u8; 2] = [0x01, 0x00];
const ENVELOPE_ALGORITHM: &[u8; 4] = b"RSA1";
const KIND_KEY_REQUEST: u16 = 0;
const KIND_SRP: u16 = 2;
const SERVER_KEY_FORM: u16 = 1;
const SERVER_SRP_FORM: u32 = 2;
const RSA_LEN: usize = 256;
// Apple's viewer pads both SRP envelopes with 384 bytes after their body; the Mac ignores them.
const TRAILING_LEN: usize = 384;
pub(crate) const MAX_SERVER_MESSAGE: usize = 8192;
pub(crate) const MAX_USERNAME_LEN: usize = 234;
pub(crate) const CLIENT_NONCE_LEN: usize = 16;

// The selector and the request in one piece: the Mac closes a connection that sends them apart.
pub(crate) fn key_request() -> Vec<u8> {
    let mut out = vec![crate::messages::SECURITY_RSA_SRP];
    put_u32(&mut out, 10);
    out.extend_from_slice(&ENVELOPE_VERSION);
    out.extend_from_slice(ENVELOPE_ALGORITHM);
    put_u16(&mut out, KIND_KEY_REQUEST.into());
    put_u16(&mut out, 0);
    out
}

pub(crate) fn server_key_der(message: &[u8]) -> Result<&[u8], Error> {
    let mut reader = Reader::new(message);
    if reader.u16("the Mac's key")? != SERVER_KEY_FORM {
        return Err(Error::protocol(
            "the Mac answered the key request with something else",
        ));
    }
    let der_len = reader.u32("the Mac's key")? as usize;
    let der = reader.take(der_len, "the Mac's key")?;
    if reader.rest().iter().any(|&b| b != 0) {
        return Err(Error::protocol(
            "the Mac's key is followed by unexpected bytes",
        ));
    }
    Ok(der)
}

pub(crate) fn parse_server_key(der: &[u8]) -> Result<PublicKey, Error> {
    let key = PublicKey::from_public_key_der(der)
        .map_err(|_| Error::protocol("the Mac's key is not an RSA public key"))?;
    if key.size() != RSA_LEN {
        return Err(Error::protocol(format!(
            "the Mac's key has {} bits, not 2048",
            key.n_bits_precision()
        )));
    }
    Ok(key)
}

fn envelope(kind: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + 8 + body.len());
    put_u32(&mut out, 8 + body.len());
    out.extend_from_slice(&ENVELOPE_VERSION);
    out.extend_from_slice(ENVELOPE_ALGORITHM);
    put_u16(&mut out, kind.into());
    out.extend_from_slice(body);
    out
}

// SRP's first message, sealed to the Mac's key: an empty string, the user name, an empty string
// and an empty opaque value.
pub(crate) fn identity_envelope<R: CryptoRng + ?Sized>(
    key: &PublicKey,
    rng: &mut R,
    username: &str,
) -> Result<Vec<u8>, Error> {
    let mut message = Vec::new();
    put_u32(&mut message, 2 + 2 + username.len() + 2 + 1);
    put_u16(&mut message, 0);
    put_u16(&mut message, username.len());
    message.extend_from_slice(username.as_bytes());
    put_u16(&mut message, 0);
    put_u8(&mut message, 0);
    let sealed = key
        .encrypt(rng, Pkcs1v15Encrypt, &message)
        .map_err(|_| Error::InvalidInput("the user name does not fit the Mac's key"))?;
    let mut body = Vec::with_capacity(2 + RSA_LEN + TRAILING_LEN);
    put_u16(&mut body, sealed.len());
    body.extend_from_slice(&sealed);
    body.resize(2 + sealed.len() + TRAILING_LEN, 0);
    Ok(envelope(KIND_SRP, &body))
}

// None is an envelope with an outer length of zero and nothing after it: how the Mac refuses.
fn srp_payload<'a>(message: &'a [u8], what: &str) -> Result<Option<&'a [u8]>, Error> {
    let mut reader = Reader::new(message);
    let form = reader.u32(what)?;
    if form >> 16 == u32::from(SERVER_KEY_FORM) {
        return Err(Error::protocol(
            "the Mac could not read the login envelope sealed to its key",
        ));
    }
    if form != SERVER_SRP_FORM {
        return Err(Error::protocol(format!(
            "{what} has the unknown form {form:#x}"
        )));
    }
    let outer = usize::from(reader.u16(what)?);
    if outer == 0 && reader.remaining() == 0 {
        return Ok(None);
    }
    let inner = reader.u32(what)? as usize;
    if outer != inner + 4 || reader.remaining() != inner {
        return Err(Error::protocol(format!("{what} has inconsistent lengths")));
    }
    Ok(Some(reader.rest()))
}

pub(crate) fn parse_challenge(message: &[u8]) -> Result<srp::Challenge, Error> {
    const WHAT: &str = "the SRP challenge";
    let payload = srp_payload(message, WHAT)?
        .ok_or_else(|| Error::protocol("the Mac sent an empty SRP challenge"))?;
    let mut reader = Reader::new(payload);
    let status = reader.u8(WHAT)?;
    if status != 0 {
        return Err(Error::protocol(format!(
            "the SRP challenge reports status {status}"
        )));
    }
    let len = usize::from(reader.u16(WHAT)?);
    let modulus = reader.take(len, WHAT)?;
    let len = usize::from(reader.u16(WHAT)?);
    let generator = reader.take(len, WHAT)?;
    let len = usize::from(reader.u8(WHAT)?);
    let salt = reader.take(len, WHAT)?;
    let len = usize::from(reader.u16(WHAT)?);
    let server_public = reader.take(len, WHAT)?;
    let iterations = reader.u64(WHAT)?;
    let len = usize::from(reader.u16(WHAT)?);
    let options = reader.take(len, WHAT)?;
    srp::Challenge::new(modulus, generator, salt, server_public, iterations, options)
}

// SRP's third message travels in clear inside the envelope: A, M1, the options string echoed
// and the client's nonce.
pub(crate) fn proof_envelope(
    proof: &srp::Proof,
    options: &[u8],
    nonce: &[u8; CLIENT_NONCE_LEN],
) -> Vec<u8> {
    let mut message = Vec::new();
    put_u16(&mut message, srp::MODULUS_LEN);
    message.extend_from_slice(proof.client_public.as_slice());
    put_u8(&mut message, srp::HASH_LEN);
    message.extend_from_slice(&proof.client_proof);
    put_u16(&mut message, options.len());
    message.extend_from_slice(options);
    put_u8(&mut message, CLIENT_NONCE_LEN);
    message.extend_from_slice(nonce);

    let mut body = Vec::with_capacity(2 + 4 + message.len() + TRAILING_LEN);
    put_u16(&mut body, message.len() + 4);
    put_u32(&mut body, message.len());
    body.extend_from_slice(&message);
    body.resize(body.len() + TRAILING_LEN, 0);
    envelope(KIND_SRP, &body)
}

pub(crate) fn parse_server_proof(message: &[u8]) -> Result<[u8; srp::HASH_LEN], Error> {
    const WHAT: &str = "the Mac's SRP proof";
    let mut reader = Reader::new(srp_payload(message, WHAT)?.ok_or(Error::AuthenticationFailed)?);
    let len = usize::from(reader.u8(WHAT)?);
    if len != srp::HASH_LEN {
        return Err(Error::protocol(format!(
            "the Mac's SRP proof is {len} bytes, not {}",
            srp::HASH_LEN
        )));
    }
    reader.array(WHAT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_request_is_fifteen_bytes_with_its_selector() {
        assert_eq!(
            key_request(),
            [0x21, 0, 0, 0, 10, 1, 0, b'R', b'S', b'A', b'1', 0, 0, 0, 0]
        );
    }

    #[test]
    fn refuses_a_key_answer_that_is_not_an_rsa_2048_key() {
        let mut message = vec![0, 1];
        message.extend_from_slice(&3u32.to_be_bytes());
        message.extend_from_slice(&[0x30, 0x01, 0x00, 0x00]);
        assert_eq!(server_key_der(&message).unwrap(), &[0x30, 0x01, 0x00]);
        assert!(parse_server_key(&[0x30, 0x01, 0x00]).is_err());
        assert!(server_key_der(&[0, 2, 0, 0, 0, 0]).is_err());
        assert!(server_key_der(&[0, 1, 0xff, 0xff, 0xff, 0xff]).is_err());
        assert!(server_key_der(&[0, 1, 0, 0, 0, 1, 0x30, 0x01]).is_err());
    }

    #[test]
    fn tells_a_key_answer_from_a_challenge() {
        let mut message = vec![0, 1, 0, 0, 0, 2, 0x30, 0x00];
        let result = parse_challenge(&message);
        assert!(matches!(result, Err(Error::Protocol(text)) if text.contains("could not read")));
        message[1] = 7;
        assert!(parse_challenge(&message).is_err());
    }

    #[test]
    fn an_empty_envelope_is_a_refused_login() {
        // The body of the 10 bytes a Mac on macOS 27 sent for a wrong password.
        let refusal = [0, 0, 0, 2, 0, 0];
        assert!(matches!(
            parse_server_proof(&refusal),
            Err(Error::AuthenticationFailed)
        ));
        assert!(matches!(parse_challenge(&refusal), Err(Error::Protocol(_))));
        assert!(matches!(
            parse_server_proof(&[0, 0, 0, 2, 0, 0, 0]),
            Err(Error::Protocol(_))
        ));
        let mut message = 2u32.to_be_bytes().to_vec();
        message.extend_from_slice(&5u16.to_be_bytes());
        message.extend_from_slice(&1u32.to_be_bytes());
        message.push(0);
        assert!(matches!(
            parse_server_proof(&message),
            Err(Error::Protocol(_))
        ));
        let mut message = 2u32.to_be_bytes().to_vec();
        message.extend_from_slice(&69u16.to_be_bytes());
        message.extend_from_slice(&65u32.to_be_bytes());
        message.push(64);
        message.extend_from_slice(&[7; 64]);
        assert_eq!(parse_server_proof(&message).unwrap(), [7; 64]);
    }

    #[test]
    fn refuses_inconsistent_srp_lengths() {
        let mut message = 2u32.to_be_bytes().to_vec();
        message.extend_from_slice(&9u16.to_be_bytes());
        message.extend_from_slice(&4u32.to_be_bytes());
        message.extend_from_slice(&[0; 4]);
        let result = parse_challenge(&message);
        assert!(matches!(result, Err(Error::Protocol(text)) if text.contains("inconsistent")));
    }
}
