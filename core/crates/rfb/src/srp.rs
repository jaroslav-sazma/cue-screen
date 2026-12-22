use std::sync::OnceLock;

use crypto_bigint::modular::{FixedMontyForm, FixedMontyParams};
use crypto_bigint::{Odd, U512, U1024, U4096};
use sha2::{Digest, Sha512};
use zeroize::{Zeroize, Zeroizing};

use crate::Error;

pub(crate) const MODULUS_LEN: usize = 512;
pub(crate) const HASH_LEN: usize = 64;
pub(crate) const PASSWORD_KEY_LEN: usize = 128;
pub(crate) const GENERATOR: u8 = 5;
pub(crate) const MAX_ITERATIONS: u64 = 1_000_000;

// RFC 5054, appendix A: the 4096-bit group.
pub(crate) const MODULUS: [u8; MODULUS_LEN] = decode_hex(concat!(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD1",
    "29024E088A67CC74020BBEA63B139B22514A08798E3404DD",
    "EF9519B3CD3A431B302B0A6DF25F14374FE1356D6D51C245",
    "E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED",
    "EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3D",
    "C2007CB8A163BF0598DA48361C55D39A69163FA8FD24CF5F",
    "83655D23DCA3AD961C62F356208552BB9ED529077096966D",
    "670C354E4ABC9804F1746C08CA18217C32905E462E36CE3B",
    "E39E772C180E86039B2783A2EC07A28FB5C55DF06F4C52C9",
    "DE2BCBF6955817183995497CEA956AE515D2261898FA0510",
    "15728E5A8AAAC42DAD33170D04507A33A85521ABDF1CBA64",
    "ECFB850458DBEF0A8AEA71575D060C7DB3970F85A6E1E4C7",
    "ABF5AE8CDB0933D71E8C94E04A25619DCEE3D2261AD2EE6B",
    "F12FFA06D98A0864D87602733EC86A64521F2B18177B200C",
    "BBE117577A615D6C770988C0BAD946E208E24FA074E5AB31",
    "43DB5BFCE0FD108E4B82D120A92108011A723C12A787E6D7",
    "88719A10BDBA5B2699C327186AF4E23C1A946834B6150BDA",
    "2583E9CA2AD44CE8DBBBC2DB04DE8EF92E8EFC141FBECAA6",
    "287C59474E6BC05D99B2964FA090C3A2233BA186515BE7ED",
    "1F612970CEE2D7AFB81BDD762170481CD0069127D5B05AA9",
    "93B4EA988D8FDDC186FFB7DC90A6C08F4DF435C934063199",
    "FFFFFFFFFFFFFFFF",
));

const fn decode_hex<const N: usize>(text: &str) -> [u8; N] {
    const fn nibble(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'A'..=b'F' => c - b'A' + 10,
            _ => panic!("not an upper-case hex digit"),
        }
    }
    let text = text.as_bytes();
    assert!(text.len() == N * 2);
    let mut out = [0u8; N];
    let mut i = 0;
    while i < N {
        out[i] = nibble(text[2 * i]) << 4 | nibble(text[2 * i + 1]);
        i += 1;
    }
    out
}

type Monty = FixedMontyForm<{ U4096::LIMBS }>;

fn params() -> &'static FixedMontyParams<{ U4096::LIMBS }> {
    static PARAMS: OnceLock<FixedMontyParams<{ U4096::LIMBS }>> = OnceLock::new();
    PARAMS.get_or_init(|| {
        let modulus = Odd::new(U4096::from_be_slice(&MODULUS)).expect("the group modulus is odd");
        FixedMontyParams::new_vartime(modulus)
    })
}

fn monty(bytes: &[u8; MODULUS_LEN]) -> Monty {
    Monty::new(&U4096::from_be_slice(bytes), params())
}

fn padded(value: &Monty) -> Box<[u8; MODULUS_LEN]> {
    let mut retrieved = value.retrieve();
    let mut bytes = retrieved.to_be_bytes();
    let mut out = Box::new([0u8; MODULUS_LEN]);
    out.copy_from_slice(&bytes);
    bytes.zeroize();
    retrieved.zeroize();
    out
}

fn left_pad(bytes: &[u8]) -> Box<[u8; MODULUS_LEN]> {
    let mut out = Box::new([0u8; MODULUS_LEN]);
    out[MODULUS_LEN - bytes.len()..].copy_from_slice(bytes);
    out
}

fn hash(parts: &[&[u8]]) -> [u8; HASH_LEN] {
    let mut digest = Sha512::new();
    for part in parts {
        digest.update(part);
    }
    digest.finalize().into()
}

pub(crate) struct Challenge {
    pub salt: Vec<u8>,
    pub server_public: Box<[u8; MODULUS_LEN]>,
    pub iterations: u32,
    pub options: Vec<u8>,
}

impl Challenge {
    pub(crate) fn new(
        modulus: &[u8],
        generator: &[u8],
        salt: &[u8],
        server_public: &[u8],
        iterations: u64,
        options: &[u8],
    ) -> Result<Self, Error> {
        if modulus != MODULUS {
            return Err(Error::protocol(
                "the Mac sent an SRP group other than RFC 5054's 4096-bit one",
            ));
        }
        if generator.is_empty()
            || generator[generator.len() - 1] != GENERATOR
            || generator[..generator.len() - 1].iter().any(|&b| b != 0)
        {
            return Err(Error::protocol(
                "the Mac sent an SRP generator other than 5",
            ));
        }
        if salt.is_empty() {
            return Err(Error::protocol("the Mac sent an empty SRP salt"));
        }
        if iterations == 0 || iterations > MAX_ITERATIONS {
            return Err(Error::protocol(format!(
                "the Mac asked for {iterations} PBKDF2 iterations, outside 1 to {MAX_ITERATIONS}"
            )));
        }
        if server_public.is_empty() || server_public.len() > MODULUS_LEN {
            return Err(Error::protocol(
                "the Mac's SRP public value has an invalid length",
            ));
        }
        let server_public = left_pad(server_public);
        // B is public, so comparing it in variable time leaks nothing.
        if server_public.iter().all(|&b| b == 0) || server_public.as_slice() >= MODULUS.as_slice() {
            return Err(Error::protocol(
                "the Mac's SRP public value is not in the group",
            ));
        }
        let tokens: Vec<&[u8]> = options.split(|&b| b == b',').collect();
        for required in [&b"mda=SHA-512"[..], b"kdf=SALTED-SHA512-PBKDF2"] {
            if !tokens.contains(&required) {
                return Err(Error::protocol(format!(
                    "the Mac's SRP options lack {}",
                    String::from_utf8_lossy(required)
                )));
            }
        }
        Ok(Self {
            salt: salt.to_vec(),
            server_public,
            iterations: u32::try_from(iterations).expect("bounded above"),
            options: options.to_vec(),
        })
    }
}

pub(crate) struct PasswordKey {
    salt: Vec<u8>,
    iterations: u32,
    key: Zeroizing<[u8; PASSWORD_KEY_LEN]>,
}

impl PasswordKey {
    pub(crate) fn derive(password: &[u8], salt: &[u8], iterations: u32) -> Self {
        let mut key = Zeroizing::new([0u8; PASSWORD_KEY_LEN]);
        pbkdf2::pbkdf2_hmac::<Sha512>(password, salt, iterations, key.as_mut_slice());
        Self {
            salt: salt.to_vec(),
            iterations,
            key,
        }
    }

    pub(crate) fn fits(&self, challenge: &Challenge) -> bool {
        self.salt == challenge.salt && self.iterations == challenge.iterations
    }
}

pub(crate) struct Proof {
    pub client_public: Box<[u8; MODULUS_LEN]>,
    pub client_proof: [u8; HASH_LEN],
    pub server_proof: Zeroizing<[u8; HASH_LEN]>,
    pub session_key: Zeroizing<[u8; HASH_LEN]>,
}

pub(crate) fn prove(
    challenge: &Challenge,
    password: &PasswordKey,
    secret: &Zeroizing<[u8; HASH_LEN]>,
) -> Result<Proof, Error> {
    debug_assert!(password.fits(challenge));
    let generator = left_pad(&[GENERATOR]);
    let g = monty(&generator);
    let b = monty(&challenge.server_public);

    let a = Zeroizing::new(U512::from_be_slice(secret.as_slice()));
    let client_public = padded(&g.pow(&*a));

    let inner = Zeroizing::new(hash(&[b":", password.key.as_slice()]));
    let x_bytes = Zeroizing::new(hash(&[&challenge.salt, inner.as_slice()]));
    let x = Zeroizing::new(U512::from_be_slice(x_bytes.as_slice()));

    let u = hash(&[client_public.as_slice(), challenge.server_public.as_slice()]);
    if u.iter().all(|&byte| byte == 0) {
        return Err(Error::protocol("the SRP scrambling parameter is zero"));
    }
    let u = U512::from_be_slice(&u);
    let k = monty(&left_pad(&hash(&[&MODULUS, generator.as_slice()])));

    // S = (B - k·g^x)^(a + u·x) mod N; u·x < 2^1024 - 2^512, so adding a cannot overflow.
    let ux: Zeroizing<U1024> = Zeroizing::new(u.concatenating_mul(&*x));
    let wide_a = Zeroizing::new(a.resize::<{ U1024::LIMBS }>());
    let exponent = Zeroizing::new(ux.wrapping_add(&*wide_a));
    let gx = Zeroizing::new(g.pow(&*x));
    let kgx = Zeroizing::new(k * *gx);
    let base = Zeroizing::new(b - *kgx);
    let shared = Zeroizing::new(base.pow(&*exponent));
    let mut shared_bytes = padded(&shared);
    let session_key = Zeroizing::new(hash(&[shared_bytes.as_slice()]));
    shared_bytes.zeroize();

    let hn = hash(&[&MODULUS]);
    let hg = hash(&[generator.as_slice()]);
    let mut group = [0u8; HASH_LEN];
    for (out, (n, g)) in group.iter_mut().zip(hn.iter().zip(hg)) {
        *out = n ^ g;
    }
    let client_proof = hash(&[
        &group,
        &hash(&[b""]),
        &challenge.salt,
        client_public.as_slice(),
        challenge.server_public.as_slice(),
        session_key.as_slice(),
    ]);
    let server_proof = Zeroizing::new(hash(&[
        client_public.as_slice(),
        &client_proof,
        session_key.as_slice(),
    ]));
    Ok(Proof {
        client_public,
        client_proof,
        server_proof,
        session_key,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn vector(name: &str) -> Vec<u8> {
        let line = include_str!("../testdata/kat.txt")
            .lines()
            .find(|line| line.split(' ').next() == Some(name))
            .unwrap_or_else(|| panic!("no vector {name}"));
        let value = line.split(' ').nth(1).unwrap();
        if name.ends_with("iterations") {
            return value.as_bytes().to_vec();
        }
        hex::decode(value).unwrap()
    }

    fn options() -> &'static [u8] {
        b"mda=SHA-512,replay_detection,conf+int=ChaCha20-Poly1305,kdf=SALTED-SHA512-PBKDF2"
    }

    fn kat_challenge() -> Challenge {
        challenge_with("srp_B")
    }

    fn challenge_with(server_public: &str) -> Challenge {
        let iterations: u64 = String::from_utf8(vector("srp_iterations"))
            .unwrap()
            .parse()
            .unwrap();
        Challenge::new(
            &MODULUS,
            &[5],
            &vector("srp_salt"),
            &vector(server_public),
            iterations,
            options(),
        )
        .unwrap()
    }

    #[test]
    fn the_group_is_rfc_5054s_4096_bit_prime() {
        assert_eq!(MODULUS[0], 0xff);
        assert_eq!(MODULUS[511], 0xff);
        assert_eq!(&MODULUS[8..12], &[0xc9, 0x0f, 0xda, 0xa2]);
        assert_eq!(MODULUS.as_slice(), vector("srp_N").as_slice());
    }

    #[test]
    fn matches_an_independent_implementation() {
        let challenge = kat_challenge();
        let key = PasswordKey::derive(
            &vector("srp_password"),
            &challenge.salt,
            challenge.iterations,
        );
        assert_eq!(key.key.as_slice(), vector("srp_pbkdf2").as_slice());
        let secret = Zeroizing::new(<[u8; 64]>::try_from(vector("srp_a")).unwrap());
        let proof = prove(&challenge, &key, &secret).unwrap();
        assert_eq!(proof.client_public.as_slice(), vector("srp_A").as_slice());
        assert_eq!(proof.session_key.as_slice(), vector("srp_K").as_slice());
        assert_eq!(proof.client_proof.as_slice(), vector("srp_M1").as_slice());
        assert_eq!(proof.server_proof.as_slice(), vector("srp_M2").as_slice());
    }

    #[test]
    fn matches_it_when_a_and_the_shared_secret_start_with_a_zero_byte() {
        assert_eq!(vector("srp2_A")[0], 0);
        assert_eq!(vector("srp2_S")[0], 0);
        assert_eq!(hash(&[&vector("srp2_S")]).as_slice(), vector("srp2_K"));
        let challenge = challenge_with("srp2_B");
        let key = PasswordKey::derive(
            &vector("srp_password"),
            &challenge.salt,
            challenge.iterations,
        );
        let secret = Zeroizing::new(<[u8; 64]>::try_from(vector("srp2_a")).unwrap());
        let proof = prove(&challenge, &key, &secret).unwrap();
        assert_eq!(proof.client_public.as_slice(), vector("srp2_A").as_slice());
        assert_eq!(proof.session_key.as_slice(), vector("srp2_K").as_slice());
        assert_eq!(proof.client_proof.as_slice(), vector("srp2_M1").as_slice());
        assert_eq!(proof.server_proof.as_slice(), vector("srp2_M2").as_slice());
    }

    #[test]
    fn a_wrong_password_gives_a_different_proof() {
        let challenge = kat_challenge();
        let key = PasswordKey::derive(b"wrong", &challenge.salt, challenge.iterations);
        let secret = Zeroizing::new(<[u8; 64]>::try_from(vector("srp_a")).unwrap());
        let proof = prove(&challenge, &key, &secret).unwrap();
        assert_ne!(proof.client_proof.as_slice(), vector("srp_M1").as_slice());
    }

    #[test]
    fn refuses_parameters_outside_the_documented_ones() {
        let salt = [1u8; 32];
        let b = [7u8; 512];
        let ok = |m: &[u8], g: &[u8], s: &[u8], b: &[u8], i: u64, o: &[u8]| {
            Challenge::new(m, g, s, b, i, o).is_ok()
        };
        assert!(ok(&MODULUS, &[5], &salt, &b, 1000, options()));
        assert!(ok(&MODULUS, &[0, 5], &salt, &b, 1000, options()));
        let mut other = MODULUS;
        other[100] ^= 1;
        assert!(!ok(&other, &[5], &salt, &b, 1000, options()));
        assert!(!ok(&MODULUS[1..], &[5], &salt, &b, 1000, options()));
        assert!(!ok(&MODULUS, &[2], &salt, &b, 1000, options()));
        assert!(!ok(&MODULUS, &[], &salt, &b, 1000, options()));
        assert!(!ok(&MODULUS, &[1, 5], &salt, &b, 1000, options()));
        assert!(!ok(&MODULUS, &[5], &[], &b, 1000, options()));
        assert!(!ok(&MODULUS, &[5], &salt, &b, 0, options()));
        assert!(ok(&MODULUS, &[5], &salt, &b, MAX_ITERATIONS, options()));
        assert!(!ok(
            &MODULUS,
            &[5],
            &salt,
            &b,
            MAX_ITERATIONS + 1,
            options()
        ));
        assert!(!ok(&MODULUS, &[5], &salt, &b, u64::MAX, options()));
        assert!(!ok(&MODULUS, &[5], &salt, &[0; 512], 1000, options()));
        assert!(!ok(&MODULUS, &[5], &salt, &[], 1000, options()));
        assert!(!ok(&MODULUS, &[5], &salt, &MODULUS, 1000, options()));
        assert!(!ok(&MODULUS, &[5], &salt, &[0xff; 512], 1000, options()));
        assert!(!ok(&MODULUS, &[5], &salt, &[1; 513], 1000, options()));
        assert!(ok(&MODULUS, &[5], &salt, &[3], 1000, options()));
        assert!(!ok(
            &MODULUS,
            &[5],
            &salt,
            &b,
            1000,
            b"mda=SHA-256,kdf=SALTED-SHA512-PBKDF2"
        ));
        assert!(!ok(&MODULUS, &[5], &salt, &b, 1000, b"mda=SHA-512"));
        assert!(ok(
            &MODULUS,
            &[5],
            &salt,
            &b,
            1000,
            b"kdf=SALTED-SHA512-PBKDF2,mda=SHA-512"
        ));
    }
}
