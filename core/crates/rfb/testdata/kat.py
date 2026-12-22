#!/usr/bin/env python3
# Regenerates kat.txt, the known answers of cue-rfb, independently of the crate:
#
#     python3 kat.py > kat.txt
#
# Python 3.8 or later and its standard library only; the AES below is a plain transcription of
# FIPS 197, encryption only. The second SRP vector searches deterministic seeds for an A and an S
# whose first byte is zero, so that the padding of both is exercised.

import hashlib

N = int(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74020BBEA63B139B22514A08798E3404DD"
    "EF9519B3CD3A431B302B0A6DF25F14374FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED"
    "EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3DC2007CB8A163BF0598DA48361C55D39A69163FA8FD24CF5F"
    "83655D23DCA3AD961C62F356208552BB9ED529077096966D670C354E4ABC9804F1746C08CA18217C32905E462E36CE3B"
    "E39E772C180E86039B2783A2EC07A28FB5C55DF06F4C52C9DE2BCBF6955817183995497CEA956AE515D2261898FA0510"
    "15728E5A8AAAC42DAD33170D04507A33A85521ABDF1CBA64ECFB850458DBEF0A8AEA71575D060C7DB3970F85A6E1E4C7"
    "ABF5AE8CDB0933D71E8C94E04A25619DCEE3D2261AD2EE6BF12FFA06D98A0864D87602733EC86A64521F2B18177B200C"
    "BBE117577A615D6C770988C0BAD946E208E24FA074E5AB3143DB5BFCE0FD108E4B82D120A92108011A723C12A787E6D7"
    "88719A10BDBA5B2699C327186AF4E23C1A946834B6150BDA2583E9CA2AD44CE8DBBBC2DB04DE8EF92E8EFC141FBECAA6"
    "287C59474E6BC05D99B2964FA090C3A2233BA186515BE7ED1F612970CEE2D7AFB81BDD762170481CD0069127D5B05AA9"
    "93B4EA988D8FDDC186FFB7DC90A6C08F4DF435C934063199FFFFFFFFFFFFFFFF",
    16,
)
G = 5
LEN = 512


def pad(value):
    return value.to_bytes(LEN, "big")


def sha512(*parts):
    digest = hashlib.sha512()
    for part in parts:
        digest.update(part)
    return digest.digest()


def num(data):
    return int.from_bytes(data, "big")


SBOX = [0] * 256


def _build_sbox():
    p = q = 1
    while True:
        p = p ^ ((p << 1) & 0xFF) ^ (0x1B if p & 0x80 else 0)
        q ^= q << 1
        q ^= q << 2
        q ^= q << 4
        q &= 0xFF
        if q & 0x80:
            q ^= 0x09
        rotated = q ^ ((q << 1 | q >> 7) & 0xFF) ^ ((q << 2 | q >> 6) & 0xFF)
        rotated ^= ((q << 3 | q >> 5) & 0xFF) ^ ((q << 4 | q >> 4) & 0xFF)
        SBOX[p] = rotated ^ 0x63
        if p == 1:
            break
    SBOX[0] = 0x63


_build_sbox()


def xtime(b):
    return ((b << 1) ^ 0x1B) & 0xFF if b & 0x80 else b << 1


def expand_key(key):
    words = [list(key[i : i + 4]) for i in range(0, 16, 4)]
    rcon = 1
    for i in range(4, 44):
        word = list(words[i - 1])
        if i % 4 == 0:
            word = [SBOX[b] for b in word[1:] + word[:1]]
            word[0] ^= rcon
            rcon = xtime(rcon)
        words.append([a ^ b for a, b in zip(words[i - 4], word)])
    return [sum(words[4 * r : 4 * r + 4], []) for r in range(11)]


def encrypt_block(round_keys, block):
    state = [b ^ k for b, k in zip(block, round_keys[0])]
    for r in range(1, 11):
        state = [SBOX[b] for b in state]
        state = [state[(i + 4 * (i % 4)) % 16] for i in range(16)]
        if r != 10:
            mixed = []
            for c in range(4):
                a = state[4 * c : 4 * c + 4]
                total = a[0] ^ a[1] ^ a[2] ^ a[3]
                mixed += [a[i] ^ total ^ xtime(a[i] ^ a[(i + 1) % 4]) for i in range(4)]
            state = mixed
        state = [b ^ k for b, k in zip(state, round_keys[r])]
    return bytes(state)


def ecb(key, data):
    keys = expand_key(key)
    return b"".join(encrypt_block(keys, data[i : i + 16]) for i in range(0, len(data), 16))


# FIPS 197, appendix C.1.
assert ecb(bytes(range(16)), bytes.fromhex("00112233445566778899aabbccddeeff")) == bytes.fromhex(
    "69c4e0d86a7b0430d8cdb78070b4c55a"
)


def srp(password, salt, iterations, a, b):
    pbkdf2 = hashlib.pbkdf2_hmac("sha512", password, salt, iterations, 128)
    x = num(sha512(salt, sha512(b":", pbkdf2)))
    v = pow(G, x, N)
    k = num(sha512(pad(N), pad(G)))
    big_a = pow(G, num(a), N)
    big_b = (k * v + pow(G, num(b), N)) % N
    u = num(sha512(pad(big_a), pad(big_b)))
    client_s = pow((big_b - k * pow(G, x, N)) % N, num(a) + u * x, N)
    server_s = pow(big_a * pow(v, u, N) % N, num(b), N)
    assert client_s == server_s
    key = sha512(pad(client_s))
    group = bytes(n ^ g for n, g in zip(sha512(pad(N)), sha512(pad(G))))
    m1 = sha512(group, sha512(b""), salt, pad(big_a), pad(big_b), key)
    m2 = sha512(pad(big_a), m1, key)
    return {
        "pbkdf2": pbkdf2,
        "verifier": pad(v),
        "A": pad(big_a),
        "B": pad(big_b),
        "S": pad(client_s),
        "K": key,
        "M1": m1,
        "M2": m2,
    }


def seal(chain, seq, key, body):
    filler = (16 - (2 + len(body) + 20) % 16) % 16
    covered = len(body).to_bytes(2, "big") + body + bytes(filler)
    plain = covered + hashlib.sha1(seq.to_bytes(4, "big") + covered).digest()
    keys = expand_key(key)
    out = b""
    for i in range(0, len(plain), 16):
        chain = encrypt_block(keys, bytes(p ^ c for p, c in zip(plain[i : i + 16], chain)))
        out += chain
    return chain, len(out).to_bytes(2, "big") + out


def main():
    lines = [
        "# Generated by kat.py, an independent implementation in Python (its integers, hashlib "
        "and a transcription of FIPS 197), not by this crate."
    ]

    def emit(name, value):
        lines.append(f"{name} {value.hex() if isinstance(value, bytes) else value}")

    password = b"correct horse battery staple"
    salt = bytes(range(0x40, 0x60))
    iterations = 1000
    a = bytes((3 + 7 * i) % 256 for i in range(64))
    b = bytes((5 + 11 * i) % 256 for i in range(64))
    first = srp(password, salt, iterations, a, b)
    emit("srp_N", pad(N))
    emit("srp_password", password)
    emit("srp_salt", salt)
    emit("srp_iterations", iterations)
    emit("srp_a", a)
    emit("srp_b", b)
    for name in ["verifier", "pbkdf2", "A", "B", "K", "M1", "M2"]:
        emit(f"srp_{name}", first[name])
    wrap = hashlib.sha256(first["K"]).digest()[:16]
    emit("srp_wrap", wrap)

    rec_key = bytes(range(0x10, 0x20))
    rec_iv = bytes(range(0xA0, 0xB0))
    emit("rec_key", rec_key)
    emit("rec_iv", rec_iv)
    chain, wire = rec_iv, b""
    for seq, body in enumerate([bytes([0x14, 0, 0, 4, 0, 1, 0, 4]), b"", bytes(range(100))]):
        chain, record = seal(chain, seq, rec_key, body)
        wire += record
    emit("rec_wire", wire)
    emit("rekey_body", (1).to_bytes(4, "big") + ecb(wrap, rec_key) + ecb(wrap, rec_iv))

    user = "alice".encode()
    secret = "pässwörd".encode()
    emit("ss_user", user)
    emit("ss_password", secret)
    body = bytearray(200)
    body[0:2] = (2).to_bytes(2, "big")
    body[6] = 2
    body[0x48 : 0x48 + len(user)] = user
    body[0x88 : 0x88 + len(secret)] = secret
    body[0x48:0xC8] = ecb(wrap, bytes(body[0x48:0xC8]))
    emit("ss_wire", (200).to_bytes(2, "big") + bytes(body))

    seed = 0
    while True:
        a2 = sha512(b"cue-rfb kat a", seed.to_bytes(4, "big"))
        if pad(pow(G, num(a2), N))[0] == 0:
            break
        seed += 1
    seed = 0
    while True:
        b2 = sha512(b"cue-rfb kat b", seed.to_bytes(4, "big"))
        second = srp(password, salt, iterations, a2, b2)
        if second["S"][0] == 0:
            break
        seed += 1
    emit("srp2_a", a2)
    emit("srp2_b", b2)
    for name in ["A", "B", "S", "K", "M1", "M2"]:
        emit(f"srp2_{name}", second[name])

    print("\n".join(lines))


main()
