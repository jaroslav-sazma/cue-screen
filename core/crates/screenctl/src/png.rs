use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

// An 8-bit sRGB image from rows of blue, green, red and an unused byte, each row filtered by
// its left neighbour.
pub fn encode_bgrx(
    width: u32,
    height: u32,
    rows: impl Iterator<Item = impl AsRef<[u8]>>,
) -> Vec<u8> {
    let mut out = SIGNATURE.to_vec();
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    // Perceptual intent.
    chunk(&mut out, b"sRGB", &[0]);
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(6));
    let mut line = Vec::with_capacity(1 + width as usize * 3);
    for row in rows {
        line.clear();
        line.push(1);
        let mut previous = [0u8; 3];
        for pixel in row.as_ref().as_chunks::<4>().0 {
            let rgb = [pixel[2], pixel[1], pixel[0]];
            for (value, left) in rgb.iter().zip(previous) {
                line.push(value.wrapping_sub(left));
            }
            previous = rgb;
        }
        encoder.write_all(&line).expect("writing to memory");
    }
    chunk(
        &mut out,
        b"IDAT",
        &encoder.finish().expect("writing to memory"),
    );
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = flate2::Crc::new();
    crc.update(&out[start..]);
    out.extend_from_slice(&crc.sum().to_be_bytes());
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use flate2::read::ZlibDecoder;

    use super::*;

    // CRC-32 bit by bit, independent of the encoder's.
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = u32::MAX;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    #[test]
    fn writes_signature_chunks_and_filtered_rows() {
        let rows = [
            vec![10, 20, 30, 0, 11, 22, 33, 0],
            vec![0, 0, 255, 0, 255, 255, 255, 0],
        ];
        let png = encode_bgrx(2, 2, rows.iter());
        assert_eq!(&png[..8], &SIGNATURE);
        let mut at = 8;
        let mut kinds = Vec::new();
        let mut idat = Vec::new();
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            let kind = &png[at + 4..at + 8];
            let data = &png[at + 8..at + 8 + len];
            let crc = u32::from_be_bytes(png[at + 8 + len..at + 12 + len].try_into().unwrap());
            assert_eq!(crc, crc32(&png[at + 4..at + 8 + len]));
            if kind == b"IHDR" {
                assert_eq!(data, &[0, 0, 0, 2, 0, 0, 0, 2, 8, 2, 0, 0, 0]);
            }
            if kind == b"sRGB" {
                assert_eq!(data, &[0]);
            }
            if kind == b"IDAT" {
                idat.extend_from_slice(data);
            }
            kinds.push(String::from_utf8(kind.to_vec()).unwrap());
            at += 12 + len;
        }
        assert_eq!(kinds, ["IHDR", "sRGB", "IDAT", "IEND"]);
        let mut raw = Vec::new();
        ZlibDecoder::new(idat.as_slice())
            .read_to_end(&mut raw)
            .unwrap();
        assert_eq!(raw, [1, 30, 20, 10, 3, 2, 1, 1, 255, 0, 0, 0, 255, 255]);
    }
}
