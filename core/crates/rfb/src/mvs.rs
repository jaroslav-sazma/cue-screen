// The decoder of Apple's 8×8 tile encoding 0x3f3, Standard's Adaptive quality.
//
// Adapted from OpenSSC's crates/rfb-proto/src/mvs.rs, Copyright (c) 2026 Taisuke Yamada, under
// the MIT License (see NOTICE). Changed here: this crate's errors and framebuffer, tiles clipped
// at a rectangle's edge, and the colours of command 3 and of command 4 before its first colour
// as zDesk documents them (OpenSSC derived those from disassembly without a capture that used
// them). The streams, commands 0–7, the coefficient ring, bodies 0, 1 and 2, the integer IDCT
// and its DC-only shortcut follow OpenSSC, validated there against Apple's framework.

use crate::Error;

const STREAM_MARKER: u8 = 0x6d;
const TILE: usize = 8;

// Coded coefficient `index` is stored at plane offset `SCAN[index]` (a transposed zigzag).
pub(crate) const SCAN: [usize; 64] = [
    0, 8, 1, 2, 9, 16, 24, 17, 10, 3, 4, 11, 18, 25, 32, 40, 33, 26, 19, 12, 5, 6, 13, 20, 27, 34,
    41, 48, 56, 49, 42, 35, 28, 21, 14, 7, 15, 22, 29, 36, 43, 50, 57, 58, 51, 44, 37, 30, 23, 31,
    38, 45, 52, 59, 60, 53, 46, 39, 47, 54, 61, 62, 55, 63,
];

const DEFAULT_QUANT_LUMA: [u8; 64] = [
    16, 11, 11, 14, 24, 22, 24, 33, 11, 12, 11, 11, 26, 18, 19, 23, 13, 13, 14, 24, 20, 21, 22, 28,
    13, 17, 14, 21, 23, 25, 34, 34, 17, 22, 18, 25, 31, 32, 34, 44, 24, 20, 17, 27, 35, 40, 44, 54,
    30, 35, 28, 30, 34, 44, 54, 64, 35, 30, 33, 38, 45, 55, 65, 75,
];

const DEFAULT_QUANT_CHROMA: [u8; 64] = [
    19, 19, 24, 47, 76, 99, 99, 99, 19, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99, 76, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];

fn invalid(message: impl Into<String>) -> Error {
    Error::protocol(format!("Adaptive tiles: {}", message.into()))
}

#[derive(Debug, Clone, Copy)]
struct Header {
    p1: u8,
    p2: u8,
    data_off: usize,
}

impl Header {
    fn parse(body: &[u8]) -> Result<Self, Error> {
        if body.len() < 6 {
            return Err(invalid(format!("a body of {} bytes", body.len())));
        }
        let data_off =
            (usize::from(body[3]) << 16) | (usize::from(body[4]) << 8) | usize::from(body[5]);
        if data_off < 6 || data_off > body.len() {
            return Err(invalid(format!(
                "a data stream at {data_off} of a {}-byte body",
                body.len()
            )));
        }
        Ok(Self {
            p1: body[1],
            p2: body[2],
            data_off,
        })
    }
}

// Most significant bit first.
struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len() * 8 - self.pos
    }

    #[inline]
    fn exhausted(&self) -> Error {
        invalid(format!("a stream ran out at bit {}", self.pos))
    }

    #[inline]
    fn read_bit(&mut self) -> Result<u32, Error> {
        let Some(&byte) = self.data.get(self.pos >> 3) else {
            return Err(self.exhausted());
        };
        let bit = (byte >> (7 - (self.pos & 7))) & 1;
        self.pos += 1;
        Ok(u32::from(bit))
    }

    #[inline(always)]
    fn read(&mut self, bits: u32) -> Result<u32, Error> {
        let value = self.peek(bits)?;
        self.pos += bits as usize;
        Ok(value)
    }

    // Loads eight bytes and shifts where it can: per-bit reads dominated the profile.
    #[inline(always)]
    fn peek(&self, bits: u32) -> Result<u32, Error> {
        debug_assert!(bits <= 32);
        if bits == 0 {
            return Ok(0);
        }
        let byte = self.pos >> 3;
        if let Some(word) = self.data.get(byte..byte + 8) {
            let word = u64::from_be_bytes(word.try_into().expect("8 bytes"));
            let shift = (self.pos & 7) as u32;
            return Ok(((word << shift) >> (64 - bits)) as u32);
        }
        self.peek_tail(bits)
    }

    #[cold]
    fn peek_tail(&self, bits: u32) -> Result<u32, Error> {
        if self.pos + bits as usize > self.data.len() * 8 {
            return Err(self.exhausted());
        }
        let mut value = 0u32;
        for at in self.pos..self.pos + bits as usize {
            let bit = (self.data[at >> 3] >> (7 - (at & 7))) & 1;
            value = (value << 1) | u32::from(bit);
        }
        Ok(value)
    }

    // The next 32 bits, zeros past the end of the stream.
    #[inline]
    fn peek_padded(&self) -> u32 {
        let byte = self.pos >> 3;
        let shift = (self.pos & 7) as u32;
        if let Some(word) = self.data.get(byte..byte + 8) {
            let word = u64::from_be_bytes(word.try_into().expect("8 bytes"));
            return ((word << shift) >> 32) as u32;
        }
        let mut word = [0u8; 8];
        let tail = self.data.get(byte..).unwrap_or(&[]);
        word[..tail.len()].copy_from_slice(tail);
        ((u64::from_be_bytes(word) << shift) >> 32) as u32
    }

    #[inline]
    fn skip(&mut self, bits: u32) {
        self.pos += bits as usize;
    }

    // The bit-aligned 0x6d marker, then zero padding.
    fn finish(&mut self) -> Result<(), Error> {
        let marker = self.read(8)?;
        if marker != u32::from(STREAM_MARKER) {
            return Err(invalid(format!(
                "a stream ends on {marker:#04x} at bit {}",
                self.pos - 8
            )));
        }
        while self.remaining() >= 8 {
            if self.read(8)? != 0 {
                return Err(invalid(format!(
                    "padding is not zero at bit {}",
                    self.pos - 8
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Fill,
    CopyPrevious,
    CopyAbove,
    BlackAndWhite,
    Colour,
    Dct,
    Cache16,
    CacheNext,
}

impl Command {
    fn from_code(code: u32) -> Self {
        match code {
            0 => Self::Fill,
            1 => Self::CopyPrevious,
            2 => Self::CopyAbove,
            3 => Self::BlackAndWhite,
            4 => Self::Colour,
            5 => Self::Dct,
            6 => Self::Cache16,
            _ => Self::CacheNext,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct TileRun {
    command: Command,
    tiles: u32,
}

// The command stream: a leading flag bit, then a 3-bit command and its repeat count, until the
// rectangle's tiles are covered.
struct CommandIter<'a> {
    bits: BitReader<'a>,
    left: u32,
    done: bool,
}

impl<'a> CommandIter<'a> {
    fn new(stream: &'a [u8], tiles: u32) -> Result<Self, Error> {
        let mut bits = BitReader::new(stream);
        bits.read_bit()?;
        Ok(Self {
            bits,
            left: tiles,
            done: false,
        })
    }

    fn finish(&mut self) -> Result<(), Error> {
        self.bits.finish()
    }

    fn read_run(&mut self) -> Result<u32, Error> {
        if self.bits.read_bit()? == 0 {
            return Ok(0);
        }
        let v = self.bits.read(4)?;
        if v < 15 {
            return Ok(v + 1);
        }
        let mut value = 0u32;
        for shift in [0, 7, 14] {
            let byte = self.bits.read(8)?;
            value |= (byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(16 + value);
            }
        }
        Err(invalid("a repeat count runs past three bytes"))
    }
}

impl Iterator for CommandIter<'_> {
    type Item = Result<TileRun, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.left == 0 {
            return None;
        }
        let result = self.bits.read(3).and_then(|code| {
            let command = Command::from_code(code);
            let tiles = self.read_run()? + 1;
            if tiles > self.left {
                return Err(invalid(format!(
                    "a run of {tiles} tiles where {} are left",
                    self.left
                )));
            }
            self.left -= tiles;
            Ok(TileRun { command, tiles })
        });
        self.done = result.is_err();
        Some(result)
    }
}

const PLANE: usize = 64;

#[inline]
fn i16w(x: i32) -> i16 {
    x as i16
}

#[inline]
fn half_toward_zero(x: i16) -> i32 {
    (i32::from(x) + i32::from(x < 0)) >> 1
}

#[inline]
fn coefficient_scale(index: usize, param: u8) -> i32 {
    if param < 15 {
        if index < usize::from(param) { 8 } else { 16 }
    } else if index < 6 || index < usize::from(param) {
        2
    } else {
        8
    }
}

// Coefficients of a DCT tile, chained: each tile is coded against the previous one's output,
// a chain that starts from zero in every body.
struct PortableBlocks {
    // Planes Y, Cb, Cr at 0, 64 and 128; of the chroma planes only the first coefficient is set.
    coeff: [i16; 192],
    // The luma plane in coded order, as a tile's record keeps it.
    coded: [i8; 64],
    last_reuse: bool,
    last_param: u8,
}

impl Default for PortableBlocks {
    fn default() -> Self {
        Self {
            coeff: [0; 192],
            coded: [0; 64],
            last_reuse: false,
            last_param: 0,
        }
    }
}

impl PortableBlocks {
    fn magnitude(r: &mut BitReader<'_>, index: usize) -> Result<i32, Error> {
        let k = read_unary(r, if index < 6 { 33 } else { 19 })?;
        let (suffix_bits, base) = if index < 6 {
            if k < 4 {
                (3, 4 * k + 2)
            } else {
                (4, 8 * k - 14)
            }
        } else {
            let base = match k {
                0 => 2,
                1 => 4,
                _ => 8 * k - 8,
            };
            ((k + 2).min(4), base)
        };
        let suffix = r.read(suffix_bits)?;
        let magnitude = base as i32 + (suffix >> 1) as i32;
        Ok(if suffix & 1 == 1 {
            -magnitude
        } else {
            magnitude
        })
    }

    fn decode_block(&mut self, r: &mut BitReader<'_>, p1: u8, p2: u8) -> Result<(), Error> {
        self.last_reuse = r.read_bit()? == 1;
        if !self.last_reuse {
            let out = &mut self.coeff;
            let copy_chroma = r.read_bit()? == 1;
            let param = if r.read_bit()? == 1 { p2 } else { p1 };
            self.last_param = param;
            if !copy_chroma {
                let cb = predictor_symbol(r)?;
                let cr = predictor_symbol(r)?;
                out[64] = i16w(2 * (half_toward_zero(out[64]) - cb));
                out[128] = i16w(2 * (half_toward_zero(out[128]) - cr));
            }
            let y = predictor_symbol(r)?;
            out[0] = i16w(i32::from(out[0]) - y);
            out[1..PLANE].fill(0);
            self.coded = [0; 64];
            self.coded[0] = out[0] as i8;

            let mut index = 1usize;
            while index < 64 {
                let scale = coefficient_scale(index, param);
                let head = r.peek(3)?;
                let value = if head & 4 != 0 {
                    r.skip(1);
                    Self::magnitude(r, index)?
                } else {
                    r.skip(3);
                    let code = head & 3;
                    if code == 1 {
                        if r.read_bit()? == 0 {
                            break;
                        }
                        let mut run = 3 + r.read(2)? as usize;
                        if run == 6 {
                            loop {
                                let part = r.read(3)? as usize;
                                run += part;
                                if index + run >= 64 {
                                    return Err(invalid("a run of zeros past the block"));
                                }
                                if part != 7 {
                                    break;
                                }
                            }
                        }
                        index += run;
                        continue;
                    }
                    match code {
                        0 => 0,
                        2 => 1,
                        _ => -1,
                    }
                };
                let coefficient = i16w(scale * value);
                out[SCAN[index]] = coefficient;
                self.coded[index] = coefficient as i8;
                index += 1;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct QuantTables {
    luma: [u8; 64],
    chroma: [u8; 64],
}

impl Default for QuantTables {
    fn default() -> Self {
        Self {
            luma: DEFAULT_QUANT_LUMA,
            chroma: DEFAULT_QUANT_CHROMA,
        }
    }
}

impl QuantTables {
    fn from_body(body: &[u8]) -> Result<Self, Error> {
        if body.len() != 129 {
            return Err(invalid(format!(
                "quantization tables in {} bytes, not 129",
                body.len()
            )));
        }
        let mut luma = [0u8; 64];
        let mut chroma = [0u8; 64];
        luma.copy_from_slice(&body[1..65]);
        chroma.copy_from_slice(&body[65..129]);
        Ok(Self { luma, chroma })
    }
}

// libjpeg's islow butterfly with 18-bit constants, i64 accumulators and one rounding at the end,
// to within one channel step of Apple's fixed-point transform at scale 64.
struct Idct {
    #[cfg(test)]
    reference: bool,
}

const IDCT_CONST_BITS: i32 = 18;
const FIX_0_298631336: i64 = 78284;
const FIX_0_390180644: i64 = 102284;
const FIX_0_541196100: i64 = 141871;
const FIX_0_765366865: i64 = 200636;
const FIX_0_899976223: i64 = 235923;
const FIX_1_175875602: i64 = 308249;
const FIX_1_501321110: i64 = 393562;
const FIX_1_847759065: i64 = 484379;
const FIX_1_961570560: i64 = 514214;
const FIX_2_053119869: i64 = 538213;
const FIX_2_562915447: i64 = 671853;
const FIX_3_072711026: i64 = 805493;
const IDCT_DESCALE: i32 = 2 * IDCT_CONST_BITS - 3;

#[inline(always)]
fn idct_8(x: &[i64; 8]) -> [i64; 8] {
    let z2 = x[2];
    let z3 = x[6];
    let z1 = z2.wrapping_add(z3).wrapping_mul(FIX_0_541196100);
    let tmp2 = z1.wrapping_sub(z3.wrapping_mul(FIX_1_847759065));
    let tmp3 = z1.wrapping_add(z2.wrapping_mul(FIX_0_765366865));
    let z2 = x[0];
    let z3 = x[4];
    let tmp0 = z2.wrapping_add(z3) << IDCT_CONST_BITS;
    let tmp1 = z2.wrapping_sub(z3) << IDCT_CONST_BITS;
    let tmp10 = tmp0.wrapping_add(tmp3);
    let tmp13 = tmp0.wrapping_sub(tmp3);
    let tmp11 = tmp1.wrapping_add(tmp2);
    let tmp12 = tmp1.wrapping_sub(tmp2);
    let mut tmp0 = x[7];
    let mut tmp1 = x[5];
    let mut tmp2 = x[3];
    let mut tmp3 = x[1];
    let z1 = tmp0.wrapping_add(tmp3);
    let z2 = tmp1.wrapping_add(tmp2);
    let z3 = tmp0.wrapping_add(tmp2);
    let z4 = tmp1.wrapping_add(tmp3);
    let z5 = z3.wrapping_add(z4).wrapping_mul(FIX_1_175875602);
    tmp0 = tmp0.wrapping_mul(FIX_0_298631336);
    tmp1 = tmp1.wrapping_mul(FIX_2_053119869);
    tmp2 = tmp2.wrapping_mul(FIX_3_072711026);
    tmp3 = tmp3.wrapping_mul(FIX_1_501321110);
    let z1 = z1.wrapping_mul(-FIX_0_899976223);
    let z2 = z2.wrapping_mul(-FIX_2_562915447);
    let z3 = z3.wrapping_mul(-FIX_1_961570560).wrapping_add(z5);
    let z4 = z4.wrapping_mul(-FIX_0_390180644).wrapping_add(z5);
    let tmp0 = tmp0.wrapping_add(z1).wrapping_add(z3);
    let tmp1 = tmp1.wrapping_add(z2).wrapping_add(z4);
    let tmp2 = tmp2.wrapping_add(z2).wrapping_add(z3);
    let tmp3 = tmp3.wrapping_add(z1).wrapping_add(z4);
    [
        tmp10.wrapping_add(tmp3),
        tmp11.wrapping_add(tmp2),
        tmp12.wrapping_add(tmp1),
        tmp13.wrapping_add(tmp0),
        tmp13.wrapping_sub(tmp0),
        tmp12.wrapping_sub(tmp1),
        tmp11.wrapping_sub(tmp2),
        tmp10.wrapping_sub(tmp3),
    ]
}

#[inline(always)]
fn descale(x: i64, n: i32) -> i32 {
    (x.wrapping_add(1 << (n - 1)) >> n) as i32
}

impl Idct {
    fn new() -> Self {
        Self {
            #[cfg(test)]
            reference: false,
        }
    }

    // Dequantises `coeff` (plane order) with `quant`, wrapped to i16 as `pmullw` does, and
    // returns 64 row-major samples at scale 64.
    fn plane(&self, coeff: &[i16], quant: &[u8; 64]) -> [i32; 64] {
        #[cfg(test)]
        if self.reference {
            return plane_reference(coeff, quant);
        }
        let f00 = i32::from(i16w(i32::from(coeff[0]).wrapping_mul(i32::from(quant[0]))));
        if coeff[1..].iter().all(|&c| c == 0) {
            return [8i32.wrapping_mul(f00); 64];
        }
        let dequant = |u: usize, v: usize| {
            i64::from(i16w(
                i32::from(coeff[8 * u + v]).wrapping_mul(i32::from(quant[8 * v + u])),
            ))
        };
        let mut columns = [[0i64; 8]; 8];
        let mut last = 0;
        for (u, row) in coeff.as_chunks::<8>().0.iter().enumerate() {
            if row.iter().fold(0i16, |any, &c| any | c) != 0 {
                columns[u] = idct_8(&std::array::from_fn(|v| dequant(u, v)));
                last = u;
            }
        }
        let mut res = [0i32; 64];
        if last == 0 {
            for (y, out) in res.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                *out = [descale(columns[0][y] << IDCT_CONST_BITS, IDCT_DESCALE); 8];
            }
        } else if last < 4 {
            for (y, out) in res.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                let row = idct_8(&[
                    columns[0][y],
                    columns[1][y],
                    columns[2][y],
                    columns[3][y],
                    0,
                    0,
                    0,
                    0,
                ]);
                for (slot, &value) in out.iter_mut().zip(&row) {
                    *slot = descale(value, IDCT_DESCALE);
                }
            }
        } else {
            for (y, out) in res.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                let row = idct_8(&std::array::from_fn(|u| columns[u][y]));
                for (slot, &value) in out.iter_mut().zip(&row) {
                    *slot = descale(value, IDCT_DESCALE);
                }
            }
        }
        res
    }
}

#[cfg(test)]
fn plane_reference(coeff: &[i16], quant: &[u8; 64]) -> [i32; 64] {
    let c = |u: usize| {
        if u == 0 {
            std::f64::consts::FRAC_1_SQRT_2
        } else {
            1.0
        }
    };
    let cos =
        |x: usize, u: usize| (((2 * x + 1) as f64) * u as f64 * std::f64::consts::PI / 16.0).cos();
    let mut f = [[0f64; 8]; 8];
    for (v, row) in f.iter_mut().enumerate() {
        for (u, slot) in row.iter_mut().enumerate() {
            let product = i32::from(coeff[8 * u + v]).wrapping_mul(i32::from(quant[8 * v + u]));
            *slot = f64::from(i16w(product));
        }
    }
    let mut tmp = [[0f64; 8]; 8];
    for (y, row) in tmp.iter_mut().enumerate() {
        for (u, slot) in row.iter_mut().enumerate() {
            *slot = (0..8).map(|v| c(v) * f[v][u] * cos(y, v)).sum();
        }
    }
    let mut out = [0i32; 64];
    for y in 0..8 {
        for x in 0..8 {
            let s: f64 = (0..8).map(|u| c(u) * tmp[y][u] * cos(x, u)).sum();
            out[8 * y + x] = (16.0 * s).round() as i32;
        }
    }
    out
}

#[inline]
fn sat16(x: i32) -> i32 {
    x.clamp(-32768, 32767)
}

#[inline]
fn clip8(x: i32) -> u8 {
    x.clamp(0, 255) as u8
}

// The chroma terms of one tile's conversion, hoisted out of the pixel loop. Wrapping, as the
// `pmulhw` they transcribe: refined and cached tiles reach samples a plain body never does.
#[derive(Clone, Copy)]
struct Chroma {
    green1: i32,
    green2: i32,
    blue1: i32,
    blue2: i32,
    red1: i32,
    red2: i32,
}

impl Chroma {
    #[inline(always)]
    fn new(cb: i32, cr: i32) -> Self {
        Self {
            green1: (cb.wrapping_mul(-22554)) >> 16,
            green2: sat16(((cr.wrapping_mul(18734)) >> 16).wrapping_sub(cr)),
            blue1: cb,
            blue2: sat16(cb.wrapping_add((cb.wrapping_mul(-14942)) >> 16)),
            red1: cr,
            red2: (cr.wrapping_mul(26345)) >> 16,
        }
    }

    // One pixel as a little-endian u32: blue, green, red, then the unused byte.
    #[inline(always)]
    fn bgrx(self, y: i32) -> u32 {
        let y = i32::from(i16w(y.wrapping_add(8192)));
        let green = sat16(sat16(y.wrapping_add(self.green1)).wrapping_add(self.green2));
        let blue = sat16(sat16(y.wrapping_add(self.blue1)).wrapping_add(self.blue2));
        let red = sat16(sat16(y.wrapping_add(self.red1)).wrapping_add(self.red2));
        let scale = |v: i32| u32::from(clip8(sat16(v.wrapping_add(32)) >> 6));
        scale(blue) | (scale(green) << 8) | (scale(red) << 16)
    }
}

fn round_div(num: i32, den: i32) -> i32 {
    if num >= 0 {
        (num + den / 2) / den
    } else {
        -((-num + den / 2) / den)
    }
}

// An 8-bit luma and 6-bit chroma shifted left by two, to blue, green, red and the unused byte.
fn solid_bgrx(y: u8, cb: u8, cr: u8) -> [u8; 4] {
    let y = i32::from(y);
    let cb = i32::from(cb) - 128;
    let cr = i32::from(cr) - 128;
    let red = y + round_div(1402 * cr, 1000);
    let green = y + ((-46802 * cr - 22554 * cb + 32768) >> 16);
    let blue = y + round_div(1772 * cb, 1000);
    [clip8(blue), clip8(green), clip8(red), 0]
}

// Where a body paints: the framebuffer's pixels, `stride` bytes a row.
pub(crate) struct Canvas<'a> {
    pub(crate) pixels: &'a mut [u8],
    pub(crate) width: usize,
    pub(crate) height: usize,
}

impl Canvas<'_> {
    fn stride(&self) -> usize {
        self.width * 4
    }
}

// The tiles of a rectangle in rows, and each one's place among the framebuffer's tiles.
struct Scan {
    x0: usize,
    tiles_x: usize,
    grid_skip: usize,
    col: usize,
    x: usize,
    y: usize,
    gi: usize,
    index: usize,
}

impl Scan {
    fn advance(&mut self) {
        self.index += 1;
        self.col += 1;
        self.x += TILE;
        self.gi += 1;
        if self.col == self.tiles_x {
            self.col = 0;
            self.x = self.x0;
            self.y += TILE;
            self.gi += self.grid_skip;
        }
    }
}

// A tile of a rectangle: its top left pixel and how much of it the rectangle covers.
#[derive(Clone, Copy)]
struct Tile {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Area {
    pub(crate) x: usize,
    pub(crate) y: usize,
    pub(crate) w: usize,
    pub(crate) h: usize,
}

impl Area {
    fn tile(&self, x: usize, y: usize) -> Tile {
        Tile {
            x,
            y,
            w: (self.x + self.w - x).min(TILE),
            h: (self.y + self.h - y).min(TILE),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct FrameStats {
    pub(crate) tiles: usize,
    pub(crate) dct_blocks: usize,
    #[cfg_attr(not(test), allow(dead_code))]
    commands: usize,
}

const CACHE_ENTRIES: usize = 65_000;
const CACHE_STRIDE: usize = 99;

const LUMA_AC_COUNTS: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125];

const LUMA_AC_SYMBOLS: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
    0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7,
    0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5,
    0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
    0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa,
];

// JPEG's standard luminance AC table, which a refinement reads chroma with too.
struct Huffman {
    first_code: [i32; 17],
    first_index: [i32; 17],
}

impl Huffman {
    fn luma_ac() -> Self {
        let mut first_code = [0i32; 17];
        let mut first_index = [0i32; 17];
        let mut code = 0i32;
        let mut index = 0i32;
        for len in 1..=16 {
            first_code[len] = code;
            first_index[len] = index;
            code = (code + i32::from(LUMA_AC_COUNTS[len - 1])) << 1;
            index += i32::from(LUMA_AC_COUNTS[len - 1]);
        }
        Self {
            first_code,
            first_index,
        }
    }

    fn decode(&self, r: &mut BitReader<'_>) -> Result<u8, Error> {
        let mut code = 0i32;
        for len in 1..=16 {
            code = (code << 1) | r.read_bit()? as i32;
            let offset = code - self.first_code[len];
            if (0..i32::from(LUMA_AC_COUNTS[len - 1])).contains(&offset) {
                return Ok(LUMA_AC_SYMBOLS[(self.first_index[len] + offset) as usize]);
            }
        }
        Err(invalid("a Huffman code that is no symbol"))
    }
}

// The base coefficients a full update gave a tile, which partial updates refine.
#[derive(Clone, Copy)]
struct SpatialRecord {
    param: u8,
    y: [i8; 64],
    cr_dc: i8,
    cb_dc: i8,
    generation: u32,
    source_record: i32,
    source_offset: u32,
}

impl Default for SpatialRecord {
    fn default() -> Self {
        Self {
            param: 0,
            y: [0; 64],
            cr_dc: 0,
            cb_dc: 0,
            generation: 0,
            source_record: 0,
            source_offset: 0,
        }
    }
}

// Refined tiles, 64 Y, 15 Cr and 20 Cb coefficients each, written only by a partial update's
// code 1; indices run from 1 and the write cursor wraps to 1 after 64,999.
struct CacheRing {
    entries: Vec<[u8; CACHE_STRIDE]>,
    last_read: u16,
    write_cursor: u16,
    total_insertions: u32,
}

impl CacheRing {
    fn new() -> Self {
        Self {
            entries: vec![[0u8; CACHE_STRIDE]; CACHE_ENTRIES],
            last_read: 0,
            write_cursor: 0,
            total_insertions: 0,
        }
    }

    fn read(&mut self, index: u16) -> Option<&[u8; CACHE_STRIDE]> {
        let i = usize::from(index);
        if i == 0 || i >= CACHE_ENTRIES || u32::from(index) > self.total_insertions {
            return None;
        }
        self.last_read = index;
        Some(&self.entries[i])
    }

    fn insert(&mut self, entry: [u8; CACHE_STRIDE]) {
        self.total_insertions = self.total_insertions.saturating_add(1);
        self.write_cursor = self.write_cursor.wrapping_add(1);
        if usize::from(self.write_cursor) == CACHE_ENTRIES {
            self.write_cursor = 1;
        }
        self.entries[usize::from(self.write_cursor)] = entry;
    }
}

fn expand_cache_entry(entry: &[u8; CACHE_STRIDE]) -> [i16; 192] {
    let mut coeff = [0i16; 192];
    for j in 0..64 {
        coeff[SCAN[j]] = i16::from(entry[j] as i8);
    }
    for j in 0..15 {
        coeff[128 + SCAN[j]] = i16::from(entry[64 + j] as i8);
    }
    for j in 0..20 {
        coeff[64 + SCAN[j]] = i16::from(entry[79 + j] as i8);
    }
    coeff
}

#[inline]
fn read_unary(r: &mut BitReader<'_>, limit: u32) -> Result<u32, Error> {
    let ones = r.peek_padded().leading_ones();
    if ones < 32 && ones < limit && (ones as usize) < r.remaining() {
        r.skip(ones + 1);
        return Ok(ones);
    }
    read_unary_slow(r, limit)
}

#[cold]
fn read_unary_slow(r: &mut BitReader<'_>, limit: u32) -> Result<u32, Error> {
    let mut ones = 0;
    while r.read_bit()? == 1 {
        ones += 1;
        if ones >= limit {
            return Err(invalid("a unary prefix past its limit"));
        }
    }
    Ok(ones)
}

// A symbol of at most 29 bits, a unary prefix of up to 24 ones, is taken from one load.
#[inline]
fn predictor_symbol(r: &mut BitReader<'_>) -> Result<i32, Error> {
    let word = r.peek_padded();
    let k = word.leading_ones();
    if k <= 24 {
        let suffix_bits = (k + 1).min(4);
        let suffix = (word << (k + 1)) >> (32 - suffix_bits);
        let mut used = k + 1 + suffix_bits;
        let value = if k == 0 {
            if suffix == 0 {
                0
            } else {
                used += 1;
                if (word >> (32 - used)) & 1 == 1 {
                    -1
                } else {
                    1
                }
            }
        } else {
            let base = if k < 3 { 1 << k } else { 8 * k - 16 };
            let magnitude = (base + (suffix >> 1)) as i32;
            if suffix & 1 == 1 {
                -magnitude
            } else {
                magnitude
            }
        };
        if used as usize <= r.remaining() {
            r.skip(used);
            return Ok(value);
        }
    }
    predictor_symbol_slow(r)
}

#[cold]
fn predictor_symbol_slow(r: &mut BitReader<'_>) -> Result<i32, Error> {
    let k = read_unary(r, 39)?;
    let suffix = r.read((k + 1).min(4))?;
    if k == 0 {
        if suffix == 0 {
            return Ok(0);
        }
        let negative = r.read_bit()? == 1;
        return Ok(if negative { -1 } else { 1 });
    }
    let base = if k < 3 { 1 << k } else { 8 * k - 16 };
    let magnitude = (base + (suffix >> 1)) as i32;
    Ok(if suffix & 1 == 1 {
        -magnitude
    } else {
        magnitude
    })
}

fn refine_step(old: i8, r: &mut BitReader<'_>, width: u32) -> Result<i8, Error> {
    if old != 0 {
        let v = r.read(width)? as i32;
        let delta = if old > 0 { v } else { -v };
        return Ok((i32::from(old) + delta) as i8);
    }
    if width != 1 {
        return Ok(predictor_symbol(r)? as i8);
    }
    if r.read(1)? == 0 {
        return Ok(0);
    }
    Ok(if r.read(1)? == 1 { -1 } else { 1 })
}

// JPEG's run and size coding, into `plane` in plane order.
fn decode_ac(
    plane: &mut [i16; 64],
    count: u8,
    r: &mut BitReader<'_>,
    huff: &Huffman,
) -> Result<(), Error> {
    let count = usize::from(count);
    let mut cursor = 0usize;
    while cursor < count {
        let symbol = huff.decode(r)?;
        let (run, size) = (usize::from(symbol >> 4), u32::from(symbol & 15));
        if size == 0 {
            if run != 15 {
                break;
            }
            cursor += 16;
        } else {
            cursor += run;
            let pos = 1 + cursor;
            if pos >= 64 {
                break;
            }
            let raw = r.read(size)? as i32;
            let value = if raw < (1 << (size - 1)) {
                raw + 1 - (1 << size)
            } else {
                raw
            };
            plane[SCAN[pos]] = value as i16;
            cursor += 1;
        }
    }
    Ok(())
}

const WHITE: [u8; 4] = [255, 255, 255, 0];
const BLACK: [u8; 4] = [0, 0, 0, 0];
// The second colour of a two-colour tile before any was read: (254, 213, 181).
const FIRST_PAIR: [[u8; 4]; 2] = [WHITE, [181, 213, 254, 0]];

// The state Adaptive tiles keep for a session: the tables, a record for every tile of the
// framebuffer and the ring of refined tiles. A new size, even one on the same tile grid, drops the
// records and keeps the tables and the ring, as OpenSSC's resize does.
pub(crate) struct MvsDecoder {
    quant: QuantTables,
    idct: Idct,
    huffman: Huffman,
    size: (usize, usize),
    grid_width: usize,
    grid_height: usize,
    generation: u32,
    records: Vec<SpatialRecord>,
    prev_record: SpatialRecord,
    cache: CacheRing,
}

impl MvsDecoder {
    pub(crate) fn new(width: usize, height: usize) -> Self {
        let mut decoder = Self {
            quant: QuantTables::default(),
            idct: Idct::new(),
            huffman: Huffman::luma_ac(),
            size: (usize::MAX, usize::MAX),
            grid_width: 0,
            grid_height: 0,
            generation: 0,
            records: Vec::new(),
            prev_record: SpatialRecord::default(),
            cache: CacheRing::new(),
        };
        decoder.fit(width, height);
        decoder
    }

    fn fit(&mut self, width: usize, height: usize) {
        if (width, height) != self.size {
            self.size = (width, height);
            self.grid_width = width.div_ceil(TILE);
            self.grid_height = height.div_ceil(TILE);
            self.records = vec![SpatialRecord::default(); self.grid_width * self.grid_height];
        }
    }

    // Applies one body; the quantization tables paint nothing and return None.
    pub(crate) fn apply(
        &mut self,
        body: &[u8],
        area: Area,
        canvas: &mut Canvas<'_>,
    ) -> Result<Option<FrameStats>, Error> {
        match body.first() {
            Some(2) => {
                self.quant = QuantTables::from_body(body)?;
                Ok(None)
            }
            Some(kind @ (0 | 1)) => {
                if area.w == 0
                    || area.h == 0
                    || area.x + area.w > canvas.width
                    || area.y + area.h > canvas.height
                {
                    return Err(invalid(format!(
                        "a rectangle {}×{} at {},{} on a {}×{} framebuffer",
                        area.w, area.h, area.x, area.y, canvas.width, canvas.height
                    )));
                }
                self.fit(canvas.width, canvas.height);
                let stats = if *kind == 0 {
                    self.decode_full(body, area, canvas)?
                } else {
                    self.decode_partial(body, area, canvas)?
                };
                Ok(Some(stats))
            }
            Some(kind) => Err(invalid(format!("a body of kind {kind}"))),
            None => Err(invalid("an empty body")),
        }
    }

    // The three coefficient planes of a tile, transformed and converted, onto the canvas.
    fn render(&self, coeff: &[i16; 192], canvas: &mut Canvas<'_>, tile: Tile) {
        let luma = self.idct.plane(&coeff[..64], &self.quant.luma);
        let mut words = [0u32; TILE * TILE];
        if coeff[65..128].iter().all(|&c| c == 0) && coeff[129..192].iter().all(|&c| c == 0) {
            let chroma_dc = |dc: i16| {
                8 * i32::from(i16w(
                    i32::from(dc).wrapping_mul(i32::from(self.quant.chroma[0])),
                ))
            };
            let chroma = Chroma::new(chroma_dc(coeff[64]), chroma_dc(coeff[128]));
            for (word, &sample) in words.iter_mut().zip(luma.iter()) {
                *word = chroma.bgrx(sample);
            }
        } else {
            let cb = self.idct.plane(&coeff[64..128], &self.quant.chroma);
            let cr = self.idct.plane(&coeff[128..192], &self.quant.chroma);
            for ((word, &sample), (&cb, &cr)) in words
                .iter_mut()
                .zip(luma.iter())
                .zip(cb.iter().zip(cr.iter()))
            {
                *word = Chroma::new(cb, cr).bgrx(sample);
            }
        }
        let stride = canvas.stride();
        if tile.w == TILE {
            for (row, words) in words.as_chunks::<TILE>().0.iter().take(tile.h).enumerate() {
                let dst = (tile.y + row) * stride + tile.x * 4;
                let mut bytes = [0u8; TILE * 4];
                for (pixel, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
                    *pixel = word.to_le_bytes();
                }
                canvas.pixels[dst..dst + TILE * 4].copy_from_slice(&bytes);
            }
            return;
        }
        for (row, words) in words.as_chunks::<TILE>().0.iter().take(tile.h).enumerate() {
            let dst = (tile.y + row) * stride + tile.x * 4;
            for (pixel, word) in canvas.pixels[dst..dst + tile.w * 4]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(words)
            {
                pixel.copy_from_slice(&word.to_le_bytes());
            }
        }
    }

    fn cached(&mut self, index: u16) -> Option<[i16; 192]> {
        self.cache.read(index).map(expand_cache_entry)
    }

    fn decode_full(
        &mut self,
        body: &[u8],
        area: Area,
        canvas: &mut Canvas<'_>,
    ) -> Result<FrameStats, Error> {
        let stride = canvas.stride();
        let header = Header::parse(body)?;
        let tiles_x = area.w.div_ceil(TILE);
        let tiles_y = area.h.div_ceil(TILE);
        let total = tiles_x * tiles_y;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let grid_width = self.grid_width;

        let mut commands = CommandIter::new(&body[6..header.data_off], total as u32)?;
        let mut payload = BitReader::new(&body[header.data_off..]);
        let mut blocks = PortableBlocks::default();
        let mut single = BLACK;
        let mut pair = FIRST_PAIR;
        let mut stats = FrameStats::default();

        let (x0, y0) = (area.x, area.y);
        let mut scan = Scan {
            x0,
            tiles_x,
            grid_skip: grid_width - tiles_x,
            col: 0,
            x: x0,
            y: y0,
            gi: (y0 / TILE) * grid_width + x0 / TILE,
            index: 0,
        };
        for run in &mut commands {
            let run = run?;
            stats.commands += 1;
            let mut left = run.tiles as usize;
            while left > 0 {
                let (x, y, gi, index, col) = (scan.x, scan.y, scan.gi, scan.index, scan.col);
                if run.command == Command::Fill {
                    // Runs of white are long: fill them a row of tiles at a time.
                    let span = (tiles_x - col).min(left);
                    let right = (x + span * TILE).min(area.x + area.w);
                    let rows = (area.y + area.h - y).min(TILE);
                    fill(
                        canvas,
                        Tile {
                            x,
                            y,
                            w: right - x,
                            h: rows,
                        },
                        WHITE,
                    );
                    for _ in 0..span {
                        if let Some(record) = self.records.get_mut(scan.gi) {
                            record.generation = generation;
                            record.source_record = -1;
                        }
                        scan.advance();
                    }
                    left -= span;
                    stats.tiles += span;
                    continue;
                }
                let tile = area.tile(x, y);
                if let Some(record) = self.records.get_mut(gi) {
                    record.generation = generation;
                    record.source_record = -1;
                }
                match run.command {
                    Command::Fill => unreachable!("filled above"),
                    Command::CopyPrevious => {
                        let source = if index > 0 {
                            if col > 0 {
                                Some((x - TILE, y))
                            } else {
                                Some((x0 + (tiles_x - 1) * TILE, y - TILE))
                            }
                        } else if x0 >= TILE {
                            Some((x0 - TILE, y0))
                        } else {
                            None
                        };
                        if !source.is_some_and(|(sx, sy)| copy_tile(canvas, sx, sy, tile)) {
                            fill(canvas, tile, WHITE);
                        }
                        if let Some(record) = self.records.get_mut(gi) {
                            record.source_record = gi as i32 - 1;
                            if let Some((sx, sy)) = source {
                                record.source_offset = (sy * stride + sx * 4) as u32;
                            }
                        }
                    }
                    Command::CopyAbove => {
                        let source = if index >= tiles_x {
                            Some((x, y - TILE))
                        } else if y0 >= TILE {
                            Some((x, y0 - TILE))
                        } else {
                            None
                        };
                        if !source.is_some_and(|(sx, sy)| copy_tile(canvas, sx, sy, tile)) {
                            fill(canvas, tile, WHITE);
                        }
                        if let Some(record) = self.records.get_mut(gi) {
                            record.source_record = gi as i32 - grid_width as i32;
                            if let Some((sx, sy)) = source {
                                record.source_offset = (sy * stride + sx * 4) as u32;
                            }
                        }
                    }
                    Command::Colour => {
                        let two = payload.read(1)? == 1;
                        let reuse = payload.read(1)? == 1;
                        if two {
                            if !reuse {
                                for slot in &mut pair {
                                    *slot = read_colour(&mut payload)?;
                                }
                            }
                            masked(&mut payload, pair, canvas, tile)?;
                        } else {
                            if !reuse {
                                single = read_colour(&mut payload)?;
                            }
                            fill(canvas, tile, single);
                        }
                    }
                    Command::BlackAndWhite => masked(&mut payload, [WHITE, BLACK], canvas, tile)?,
                    Command::Dct => {
                        blocks.decode_block(&mut payload, header.p1, header.p2)?;
                        self.render(&blocks.coeff, canvas, tile);
                        let record = if blocks.last_reuse {
                            self.prev_record
                        } else {
                            SpatialRecord {
                                generation,
                                source_record: -1,
                                param: blocks.last_param,
                                y: blocks.coded,
                                cr_dc: blocks.coeff[128] as i8,
                                cb_dc: blocks.coeff[64] as i8,
                                source_offset: 0,
                            }
                        };
                        if let Some(slot) = self.records.get_mut(gi) {
                            *slot = record;
                        }
                        self.prev_record = record;
                        stats.dct_blocks += 1;
                    }
                    Command::Cache16 => {
                        let cache_index = payload.read(16)? as u16;
                        if let Some(coeff) = self.cached(cache_index) {
                            self.render(&coeff, canvas, tile);
                        }
                    }
                    Command::CacheNext => {
                        let cache_index = self.cache.last_read.wrapping_add(1);
                        if let Some(coeff) = self.cached(cache_index) {
                            self.render(&coeff, canvas, tile);
                        }
                    }
                }
                scan.advance();
                stats.tiles += 1;
                left -= 1;
            }
        }
        let index = scan.index;
        if index != total {
            return Err(invalid(format!(
                "a body painted {index} of its {total} tiles"
            )));
        }
        commands.finish()?;
        payload.finish()?;
        Ok(stats)
    }

    // One stream of 2-bit codes, one a tile, with their operands, ending with `mvs`.
    fn decode_partial(
        &mut self,
        body: &[u8],
        area: Area,
        canvas: &mut Canvas<'_>,
    ) -> Result<FrameStats, Error> {
        if body.len() < 4 {
            return Err(invalid(format!("a partial update of {} bytes", body.len())));
        }
        let cr_count = body[1].min(64);
        let cb_count = body[2].min(64);
        let mut bits = BitReader::new(&body[3..]);
        let grid_width = self.grid_width;
        let tiles_x = area.w.div_ceil(TILE);
        let tiles_y = area.h.div_ceil(TILE);
        let mut stats = FrameStats::default();

        for ly in 0..tiles_y {
            for lx in 0..tiles_x {
                let gi = (area.y / TILE + ly) * grid_width + area.x / TILE + lx;
                let tile = area.tile(area.x + lx * TILE, area.y + ly * TILE);
                match bits.read(2)? {
                    0 => {}
                    3 => {
                        let cache_index = if bits.read_bit()? == 1 {
                            self.cache.last_read.wrapping_add(1)
                        } else {
                            bits.read(16)? as u16
                        };
                        if let Some(coeff) = self.cached(cache_index) {
                            self.render(&coeff, canvas, tile);
                        }
                    }
                    2 => {
                        let record = self.records.get(gi).copied().unwrap_or_default();
                        let source = usize::try_from(record.source_record)
                            .ok()
                            .and_then(|i| self.records.get(i));
                        if source.is_some_and(|source| source.generation == record.generation) {
                            copy_tile_from_offset(canvas, record.source_offset as usize, tile);
                        }
                    }
                    _ => {
                        let record = self.records.get(gi).copied().unwrap_or_default();
                        let (coeff, ring) =
                            refine(&record, &mut bits, cr_count, cb_count, &self.huffman)?;
                        self.render(&coeff, canvas, tile);
                        self.cache.insert(ring);
                        stats.dct_blocks += 1;
                    }
                }
                stats.tiles += 1;
            }
        }
        let end = [bits.read(8)?, bits.read(8)?, bits.read(8)?];
        if end != [u32::from(b'm'), u32::from(b'v'), u32::from(b's')] {
            return Err(invalid(format!(
                "a partial update ends on {:02x} {:02x} {:02x}, not mvs",
                end[0], end[1], end[2]
            )));
        }
        Ok(stats)
    }
}

fn read_colour(payload: &mut BitReader<'_>) -> Result<[u8; 4], Error> {
    let y = payload.read(8)? as u8;
    let cb = (payload.read(6)? as u8) << 2;
    let cr = (payload.read(6)? as u8) << 2;
    Ok(solid_bgrx(y, cb, cr))
}

fn refine(
    record: &SpatialRecord,
    bits: &mut BitReader<'_>,
    cr_count: u8,
    cb_count: u8,
    huff: &Huffman,
) -> Result<([i16; 192], [u8; CACHE_STRIDE]), Error> {
    let mut out = [0i16; 192];
    let mut ring = [0u8; CACHE_STRIDE];
    out[0] = i16::from(record.y[0]);
    ring[0] = out[0] as u8;
    let param = usize::from(record.param);
    let n = (bits.read(6)? as usize + 1).min(64);
    for j in 1..n {
        let width = match (param >= 15, j < param) {
            (true, true) => 1,
            (true, false) => 3,
            (false, true) => 3,
            (false, false) => 4,
        };
        let value = refine_step(record.y[j], bits, width)?;
        out[SCAN[j]] = i16::from(value);
        ring[j] = value as u8;
    }
    out[128] = i16::from(refine_step(record.cr_dc, bits, 1)?);
    let [_, cb_plane, cr_plane] = out.as_chunks_mut::<PLANE>().0 else {
        unreachable!("three planes");
    };
    decode_ac(cr_plane, cr_count, bits, huff)?;
    cb_plane[0] = i16::from(refine_step(record.cb_dc, bits, 1)?);
    decode_ac(cb_plane, cb_count, bits, huff)?;
    for j in 0..15 {
        ring[64 + j] = out[128 + SCAN[j]] as u8;
    }
    for j in 0..20 {
        ring[79 + j] = out[64 + SCAN[j]] as u8;
    }
    Ok((out, ring))
}

fn fill(canvas: &mut Canvas<'_>, tile: Tile, pixel: [u8; 4]) {
    let stride = canvas.stride();
    for row in 0..tile.h {
        let dst = (tile.y + row) * stride + tile.x * 4;
        for chunk in canvas.pixels[dst..dst + tile.w * 4]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
        {
            chunk.copy_from_slice(&pixel);
        }
    }
}

// False when the source does not lie inside the framebuffer.
fn copy_tile(canvas: &mut Canvas<'_>, sx: usize, sy: usize, tile: Tile) -> bool {
    if sx + tile.w > canvas.width || sy + tile.h > canvas.height {
        return false;
    }
    let stride = canvas.stride();
    if tile.w == TILE {
        for row in 0..tile.h {
            let src = (sy + row) * stride + sx * 4;
            let dst = (tile.y + row) * stride + tile.x * 4;
            let mut pixels = [0u8; TILE * 4];
            pixels.copy_from_slice(&canvas.pixels[src..src + TILE * 4]);
            canvas.pixels[dst..dst + TILE * 4].copy_from_slice(&pixels);
        }
        return true;
    }
    for row in 0..tile.h {
        let src = (sy + row) * stride + sx * 4;
        let dst = (tile.y + row) * stride + tile.x * 4;
        if src != dst {
            canvas.pixels.copy_within(src..src + tile.w * 4, dst);
        }
    }
    true
}

fn copy_tile_from_offset(canvas: &mut Canvas<'_>, offset: usize, tile: Tile) {
    let stride = canvas.stride();
    let (sy, sx) = (offset / stride, (offset % stride) / 4);
    copy_tile(canvas, sx, sy, tile);
}

// A row mask, then for each row whose bit is clear a pixel mask: a set bit takes the first
// colour, a clear one the second, and a row whose bit is set is the first colour throughout.
fn masked(
    payload: &mut BitReader<'_>,
    colours: [[u8; 4]; 2],
    canvas: &mut Canvas<'_>,
    tile: Tile,
) -> Result<(), Error> {
    let stride = canvas.stride();
    let mask = payload.read(8)? as u8;
    for row in 0..TILE {
        let bits = if mask & (0x80 >> row) != 0 {
            0xff
        } else {
            payload.read(8)? as u8
        };
        if row >= tile.h {
            continue;
        }
        let dst = (tile.y + row) * stride + tile.x * 4;
        for (col, pixel) in canvas.pixels[dst..dst + tile.w * 4]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let colour = if bits & (0x80 >> col) != 0 {
                colours[0]
            } else {
                colours[1]
            };
            pixel.copy_from_slice(&colour);
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    struct BitWriter {
        bytes: Vec<u8>,
        pos: usize,
    }

    impl BitWriter {
        fn new() -> Self {
            Self {
                bytes: Vec::new(),
                pos: 0,
            }
        }

        fn bit(&mut self, one: bool) {
            if self.pos.is_multiple_of(8) {
                self.bytes.push(0);
            }
            if one {
                self.bytes[self.pos / 8] |= 0x80 >> (self.pos % 8);
            }
            self.pos += 1;
        }

        fn bits(&mut self, value: u32, n: u32) {
            for i in (0..n).rev() {
                self.bit((value >> i) & 1 == 1);
            }
        }

        fn marker(&mut self) {
            self.bits(u32::from(STREAM_MARKER), 8);
            while !self.pos.is_multiple_of(8) {
                self.bit(false);
            }
        }

        fn take(&mut self) -> Vec<u8> {
            std::mem::take(&mut self.bytes)
        }
    }

    pub(crate) struct FullBody {
        commands: BitWriter,
        payload: BitWriter,
    }

    impl FullBody {
        pub(crate) fn new() -> Self {
            let mut commands = BitWriter::new();
            commands.bit(false);
            Self {
                commands,
                payload: BitWriter::new(),
            }
        }

        fn command(&mut self, code: u32) {
            self.commands.bits(code, 3);
            self.commands.bit(false);
        }

        pub(crate) fn run(&mut self, code: u32, tiles: u32) {
            self.commands.bits(code, 3);
            match tiles {
                1 => self.commands.bit(false),
                2..=16 => {
                    self.commands.bit(true);
                    self.commands.bits(tiles - 2, 4);
                }
                _ => {
                    self.commands.bit(true);
                    self.commands.bits(15, 4);
                    let mut value = tiles - 17;
                    loop {
                        let byte = value & 0x7f;
                        value >>= 7;
                        if value == 0 {
                            self.commands.bits(byte, 8);
                            break;
                        }
                        self.commands.bits(byte | 0x80, 8);
                    }
                }
            }
        }

        pub(crate) fn solid(&mut self, y: u8, cb6: u8, cr6: u8) {
            self.command(4);
            self.payload.bit(false);
            self.payload.bit(false);
            self.payload.bits(u32::from(y), 8);
            self.payload.bits(u32::from(cb6), 6);
            self.payload.bits(u32::from(cr6), 6);
        }

        fn black_and_white(&mut self, rows: u8, pixels: &[u8]) {
            self.command(3);
            self.payload.bits(u32::from(rows), 8);
            for &p in pixels {
                self.payload.bits(u32::from(p), 8);
            }
        }

        // Not a reuse, chroma copied, precision p1, luma DC delta 0, then an optional AC
        // coefficient 1 of magnitude `m` (2 to 5) and the end of the block.
        pub(crate) fn dct(&mut self, ac1_magnitude: Option<u32>) {
            self.command(5);
            self.payload.bit(false);
            self.payload.bit(true);
            self.payload.bit(false);
            self.payload.bit(false);
            self.payload.bit(false);
            if let Some(m) = ac1_magnitude {
                assert!((2..=5).contains(&m));
                self.payload.bit(true);
                self.payload.bit(false);
                self.payload.bits(2 * (m - 2), 3);
            }
            self.payload.bit(false);
            self.payload.bits(0b01, 2);
            self.payload.bit(false);
        }

        fn cache16(&mut self, index: u16) {
            self.command(6);
            self.payload.bits(u32::from(index), 16);
        }

        pub(crate) fn bare(&mut self, code: u32) {
            self.command(code);
        }

        pub(crate) fn body(mut self, p1: u8, p2: u8) -> Vec<u8> {
            self.commands.marker();
            self.payload.marker();
            let commands = self.commands.take();
            let payload = self.payload.take();
            let data_off = 6 + commands.len();
            let mut body = vec![
                0u8,
                p1,
                p2,
                (data_off >> 16) as u8,
                (data_off >> 8) as u8,
                data_off as u8,
            ];
            body.extend_from_slice(&commands);
            body.extend_from_slice(&payload);
            body
        }
    }

    struct PartialBody {
        bits: BitWriter,
    }

    impl PartialBody {
        fn new() -> Self {
            Self {
                bits: BitWriter::new(),
            }
        }

        fn code(&mut self, code: u32) {
            self.bits.bits(code, 2);
        }

        // Refines luma index 1 of a record with y[1] == 4 at a precision of 15 or more.
        fn refine(&mut self, n: u32, ac1_bit: bool) {
            self.code(1);
            self.bits.bits(n - 1, 6);
            for j in 1..n {
                self.bits.bit(j == 1 && ac1_bit);
            }
            self.bits.bit(false);
            self.bits.bit(false);
        }

        fn cache_index(&mut self, index: u16) {
            self.code(3);
            self.bits.bit(false);
            self.bits.bits(u32::from(index), 16);
        }

        fn cache_next(&mut self) {
            self.code(3);
            self.bits.bit(true);
        }

        fn copy(&mut self) {
            self.code(2);
        }

        fn skip(&mut self) {
            self.code(0);
        }

        fn body(mut self, cr_ac: u8, cb_ac: u8) -> Vec<u8> {
            for b in b"mvs" {
                self.bits.bits(u32::from(*b), 8);
            }
            while !self.bits.pos.is_multiple_of(8) {
                self.bits.bit(false);
            }
            let mut body = vec![1u8, cr_ac, cb_ac];
            body.extend_from_slice(&self.bits.take());
            body
        }
    }

    struct Fixture {
        decoder: MvsDecoder,
        pixels: Vec<u8>,
        width: usize,
        height: usize,
    }

    impl Fixture {
        fn new(width: usize, height: usize) -> Self {
            Self {
                decoder: MvsDecoder::new(width, height),
                pixels: vec![0u8; width * height * 4],
                width,
                height,
            }
        }

        fn apply(
            &mut self,
            body: &[u8],
            x: usize,
            y: usize,
            w: usize,
            h: usize,
        ) -> Result<bool, Error> {
            let mut canvas = Canvas {
                pixels: &mut self.pixels,
                width: self.width,
                height: self.height,
            };
            Ok(self
                .decoder
                .apply(body, Area { x, y, w, h }, &mut canvas)?
                .is_some())
        }

        fn stats(&mut self, body: &[u8], x: usize, y: usize, w: usize, h: usize) -> FrameStats {
            let mut canvas = Canvas {
                pixels: &mut self.pixels,
                width: self.width,
                height: self.height,
            };
            self.decoder.fit(self.width, self.height);
            self.decoder
                .decode_full(body, Area { x, y, w, h }, &mut canvas)
                .unwrap()
        }

        fn tile(&self, tx: usize, ty: usize) -> [u8; 256] {
            let stride = self.width * 4;
            let mut tile = [0u8; 256];
            for row in 0..8 {
                let src = (ty * 8 + row) * stride + tx * 32;
                tile[row * 32..row * 32 + 32].copy_from_slice(&self.pixels[src..src + 32]);
            }
            tile
        }
    }

    fn solid_tile(bgrx: [u8; 4]) -> [u8; 256] {
        let mut tile = [0u8; 256];
        for px in tile.as_chunks_mut::<4>().0.iter_mut() {
            px.copy_from_slice(&bgrx);
        }
        tile
    }

    #[test]
    fn rgb_helper_matches_native_probes() {
        let rgb = |y: i32, cb: i32, cr: i32| {
            let w = Chroma::new(cb, cr).bgrx(y);
            [w as u8, (w >> 8) as u8, (w >> 16) as u8]
        };
        assert_eq!(rgb(0, 0, 0), [128, 128, 128]);
        assert_eq!(rgb(0, 640, 0), [146, 125, 128]);
        assert_eq!(rgb(0, 0, 640), [128, 121, 142]);
    }

    #[test]
    fn solid_helper_matches_native_tables() {
        assert_eq!(solid_bgrx(218, 128, 128), [218, 218, 218, 0]);
        assert_eq!(solid_bgrx(32, 128, 128), [32, 32, 32, 0]);
        assert_eq!(solid_bgrx(128, 128, 0), [128, 219, 0, 0]);
        assert_eq!(solid_bgrx(200, 128, 252), [200, 111, 255, 0]);
    }

    #[test]
    fn idct_dc_only_is_scale64() {
        let mut coeff = [0i16; 64];
        coeff[0] = 1;
        let plane = Idct::new().plane(&coeff, &[16u8; 64]);
        assert!(plane.iter().all(|&v| (v - 128).abs() <= 1), "{plane:?}");
    }

    #[test]
    fn the_command_set_of_a_full_update_parses_and_paints() {
        let mut f = Fixture::new(64, 32);
        let mut b = FullBody::new();
        b.solid(255, 32, 32);
        b.bare(1);
        b.dct(Some(2));
        b.cache16(9999);
        b.bare(2);
        b.bare(7);
        b.bare(0);
        b.solid(128, 32, 32);
        let stats = f.stats(&b.body(15, 25), 0, 0, 32, 16);
        assert_eq!((stats.tiles, stats.commands), (8, 8));
        let white = solid_tile(WHITE);
        assert_eq!(f.tile(0, 0), white, "solid white");
        assert_eq!(f.tile(1, 0), white, "copy previous");
        assert_eq!(f.tile(0, 1), white, "copy above");
        assert_eq!(f.tile(2, 1), white, "fill");
        assert_eq!(f.tile(3, 1), solid_tile([128, 128, 128, 0]), "solid grey");
        let dct = f.tile(2, 0);
        assert!(
            dct.as_chunks::<4>().0.iter().any(|px| px[..] != dct[0..4]),
            "a DCT tile is not flat"
        );
    }

    #[test]
    fn black_and_white_and_two_colour_tiles_take_their_documented_colours() {
        let mut f = Fixture::new(16, 8);
        let mut b = FullBody::new();
        b.black_and_white(0b1111_1110, &[0b1000_0000]);
        b.command(4);
        b.payload.bit(true);
        b.payload.bit(true);
        b.payload.bits(0xff, 8);
        f.apply(&b.body(3, 5), 0, 0, 16, 8).unwrap();
        let first = f.tile(0, 0);
        assert_eq!(&first[0..4], &WHITE);
        assert_eq!(&first[7 * 32..7 * 32 + 4], &WHITE);
        assert_eq!(&first[7 * 32 + 4..7 * 32 + 8], &BLACK);
        assert_eq!(f.tile(1, 0), solid_tile(FIRST_PAIR[0]));
    }

    #[test]
    fn a_rectangle_off_the_tile_grid_is_clipped_at_its_edges() {
        let mut f = Fixture::new(20, 12);
        f.pixels.fill(7);
        let mut b = FullBody::new();
        b.run(0, 4);
        f.apply(&b.body(3, 5), 3, 2, 13, 9).unwrap();
        for y in 0..12 {
            for x in 0..20 {
                let inside = (3..16).contains(&x) && (2..11).contains(&y);
                let px = &f.pixels[(y * 20 + x) * 4..(y * 20 + x) * 4 + 4];
                assert_eq!(px == WHITE, inside, "pixel {x},{y}");
            }
        }
        let mut long = FullBody::new();
        long.run(0, 300);
        let mut big = Fixture::new(160, 120);
        big.apply(&long.body(3, 5), 0, 0, 160, 120).unwrap();
        assert!(big.pixels.as_chunks::<4>().0.iter().all(|px| *px == WHITE));
    }

    #[test]
    fn refinement_copy_and_ring_reads() {
        let mut f = Fixture::new(64, 32);
        let mut a = FullBody::new();
        a.dct(Some(2));
        a.bare(1);
        a.dct(Some(4));
        a.bare(1);
        for _ in 0..4 {
            a.bare(0);
        }
        f.apply(&a.body(15, 25), 0, 0, 32, 16).unwrap();
        let t0_base = f.tile(0, 0);
        assert_eq!(f.tile(1, 0), t0_base, "full update copy");

        let mut b = PartialBody::new();
        b.refine(2, true);
        b.copy();
        f.apply(&b.body(0, 0), 0, 0, 16, 8).unwrap();
        let t0_refined = f.tile(0, 0);
        assert_ne!(t0_refined, t0_base);
        assert_eq!(f.tile(1, 0), t0_refined, "same-generation copy");
        assert_eq!(f.decoder.cache.total_insertions, 1);

        let mut c = PartialBody::new();
        c.refine(2, false);
        c.cache_index(1);
        f.apply(&c.body(0, 0), 16, 0, 16, 8).unwrap();
        let t2_refined = f.tile(2, 0);
        assert_ne!(t2_refined, t0_refined);
        assert_eq!(f.tile(3, 0), t0_refined, "a cache read renders the entry");
        assert_eq!(f.decoder.cache.total_insertions, 2);

        let mut d = PartialBody::new();
        d.skip();
        d.cache_next();
        f.apply(&d.body(0, 0), 16, 0, 16, 8).unwrap();
        assert_eq!(f.tile(3, 0), t2_refined, "last read + 1");

        let mut e = FullBody::new();
        e.cache16(1);
        e.bare(7);
        f.apply(&e.body(15, 25), 0, 0, 16, 8).unwrap();
        assert_eq!(f.tile(0, 0), t0_refined, "command 6");
        assert_eq!(f.tile(1, 0), t2_refined, "command 7");
    }

    #[test]
    fn a_partial_copy_needs_the_same_generation() {
        let mut f = Fixture::new(64, 32);
        let mut a = FullBody::new();
        a.dct(Some(2));
        f.apply(&a.body(15, 25), 0, 0, 8, 8).unwrap();
        let t0_base = f.tile(0, 0);
        let mut b = FullBody::new();
        b.bare(1);
        f.apply(&b.body(15, 25), 8, 0, 8, 8).unwrap();
        assert_eq!(f.tile(1, 0), t0_base);
        let mut c = PartialBody::new();
        c.refine(2, true);
        f.apply(&c.body(0, 0), 0, 0, 8, 8).unwrap();
        let t0_refined = f.tile(0, 0);
        assert_ne!(t0_refined, t0_base);
        let mut d = PartialBody::new();
        d.copy();
        f.apply(&d.body(0, 0), 8, 0, 8, 8).unwrap();
        assert_eq!(f.tile(1, 0), t0_base);
    }

    #[test]
    fn the_cache_ring_wraps_at_capacity() {
        let mut ring = CacheRing::new();
        for i in 0..CACHE_ENTRIES {
            let mut entry = [0u8; CACHE_STRIDE];
            entry[0] = (i & 0xff) as u8;
            ring.insert(entry);
        }
        assert_eq!(ring.total_insertions, CACHE_ENTRIES as u32);
        assert_eq!(ring.write_cursor, 1);
        assert!(ring.read(0).is_none());
        assert!(ring.read(CACHE_ENTRIES as u16).is_none());
        assert_eq!(ring.read(1).unwrap()[0], ((CACHE_ENTRIES - 1) & 0xff) as u8);
    }

    #[test]
    fn tables_bodies_and_bounds() {
        let mut f = Fixture::new(16, 16);
        let mut tables = vec![2u8];
        tables.extend(1..=128u8);
        assert!(!f.apply(&tables, 0, 0, 0, 0).unwrap());
        assert_eq!(f.decoder.quant.luma[0], 1);
        assert_eq!(f.decoder.quant.chroma[63], 128);
        assert!(f.apply(&tables[..128], 0, 0, 0, 0).is_err());
        assert!(f.apply(&[3], 0, 0, 8, 8).is_err());
        assert!(f.apply(&[], 0, 0, 8, 8).is_err());
        let mut b = FullBody::new();
        b.bare(0);
        let body = b.body(3, 5);
        assert!(f.apply(&body, 12, 0, 8, 8).is_err());
        assert!(f.apply(&body, 0, 0, 0, 8).is_err());
        let mut wrong_mark = body.clone();
        *wrong_mark.last_mut().unwrap() ^= 0x40;
        assert!(f.apply(&wrong_mark, 0, 0, 8, 8).is_err());
    }

    fn render_block(idct: &Idct, coeff: &[i16; 64], quant: &[u8; 64]) -> [u8; 192] {
        let y = idct.plane(&coeff[..64], quant);
        let c = idct.plane(&coeff[..64], &DEFAULT_QUANT_CHROMA);
        let mut out = [0u8; 192];
        for j in 0..64 {
            let w = Chroma::new(c[j], c[j]).bgrx(y[j]);
            out[j * 3..j * 3 + 3].copy_from_slice(&[w as u8, (w >> 8) as u8, (w >> 16) as u8]);
        }
        out
    }

    #[test]
    fn the_integer_idct_matches_the_reference_on_random_blocks() {
        let fast = Idct::new();
        let slow = Idct { reference: true };
        let mut state = 0x1234_5678_9abc_def0u64;
        let mut next = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) as u32
        };
        let quants = [DEFAULT_QUANT_LUMA, DEFAULT_QUANT_CHROMA];
        let (mut max_channel, mut max_sample) = (0i32, 0i32);
        for cap in [16i32, 64, 256, 1024, 4096, 16384, 32767] {
            for block in 0..500 {
                let mut coeff = [0i16; 64];
                coeff[0] = ((next() as i32 % (cap + 1)) - cap / 2) as i16;
                for _ in 0..[0usize, 1, 2, 4, 8, 16, 63][block % 7] {
                    let j = 1 + (next() as usize) % 63;
                    let m = (next() as i32) % (cap + 1);
                    coeff[j] = (if next() & 1 == 0 { m } else { -m }) as i16;
                }
                let quant = &quants[(block / 7) % 2];
                for (g, w) in fast
                    .plane(&coeff, quant)
                    .iter()
                    .zip(slow.plane(&coeff, quant))
                {
                    max_sample = max_sample.max((g - w).abs());
                }
                for (x, y) in render_block(&fast, &coeff, quant)
                    .iter()
                    .zip(render_block(&slow, &coeff, quant))
                {
                    max_channel = max_channel.max((i32::from(*x) - i32::from(y)).abs());
                }
            }
        }
        assert!(max_channel <= 1, "channel difference {max_channel}");
        assert!(max_sample <= 8, "sample difference {max_sample}");
    }

    // Unverified against a capture: zDesk documents these colours, OpenSSC read others from
    // disassembly. A live recording of tiles that use them will decide.
    #[test]
    fn command_3_and_command_4_keep_the_chosen_colours() {
        let mut f = Fixture::new(32, 8);
        let mut b = FullBody::new();
        b.command(4);
        b.payload.bit(true);
        b.payload.bit(true);
        b.payload.bits(0, 8);
        b.payload.bits(0x80, 8);
        for _ in 1..8 {
            b.payload.bits(0, 8);
        }
        b.command(4);
        b.payload.bit(false);
        b.payload.bit(true);
        b.black_and_white(0, &[0x0f; 8]);
        b.command(4);
        b.payload.bit(false);
        b.payload.bit(false);
        b.payload.bits(32, 8);
        b.payload.bits(32, 6);
        b.payload.bits(32, 6);
        f.apply(&b.body(3, 5), 0, 0, 32, 8).unwrap();
        let two = f.tile(0, 0);
        assert_eq!(&two[0..4], &WHITE, "the first colour of the first pair");
        assert_eq!(&two[4..8], &[181, 213, 254, 0], "its second colour");
        assert_eq!(&two[32..36], &[181, 213, 254, 0]);
        assert_eq!(
            f.tile(1, 0),
            solid_tile(BLACK),
            "a single colour before any was read"
        );
        let bw = f.tile(2, 0);
        assert_eq!((&bw[0..4], &bw[16..20]), (&BLACK[..], &WHITE[..]));
        assert_eq!(f.tile(3, 0), solid_tile([32, 32, 32, 0]));
    }

    #[test]
    fn a_new_size_on_the_same_tile_grid_drops_the_records() {
        let mut f = Fixture::new(2559, 8);
        let mut a = FullBody::new();
        a.dct(Some(2));
        f.apply(&a.body(15, 25), 0, 0, 8, 8).unwrap();
        assert_ne!(f.decoder.records[0].generation, 0);
        assert_eq!(f.decoder.records.len(), 320);
        f.width = 2560;
        f.pixels = vec![0; 2560 * 8 * 4];
        let mut skip = PartialBody::new();
        skip.skip();
        f.apply(&skip.body(0, 0), 0, 0, 8, 8).unwrap();
        assert_eq!(f.decoder.records.len(), 320);
        assert_eq!(f.decoder.records[0].generation, 0);
        assert_eq!(f.decoder.records[0].y, [0; 64]);
    }

    // One decoder across rounds, so that records, the generation and the ring carry over and
    // refinements, copies and ring reads meet the state earlier rounds left.
    #[test]
    fn mutated_bodies_never_panic() {
        let mut a = FullBody::new();
        a.dct(Some(3));
        a.bare(1);
        a.solid(30, 10, 50);
        a.black_and_white(0x0f, &[1, 2, 3, 4]);
        a.cache16(1);
        a.bare(2);
        a.dct(Some(5));
        a.bare(7);
        let full = a.body(15, 25);
        let mut p = PartialBody::new();
        p.refine(5, true);
        p.copy();
        p.cache_next();
        p.skip();
        p.refine(2, false);
        p.cache_index(1);
        let partial = p.body(14, 19);
        let mut state = 99u64;
        let mut next = |bound: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            ((state >> 33) as usize) % bound.max(1)
        };
        let mut f = Fixture::new(37, 19);
        let mut refined = 0;
        for round in 0..4000 {
            let mut body = if round % 2 == 0 {
                full.clone()
            } else {
                partial.clone()
            };
            if next(3) != 0 {
                for _ in 0..1 + next(4) {
                    let at = next(body.len());
                    body[at] ^= 1 << next(8);
                }
                if next(4) == 0 {
                    body.truncate(next(body.len()) + 1);
                }
            }
            let (x, y, w, h) = if next(2) == 0 {
                (8 * next(2), 0, 24, 16)
            } else {
                let (x, y) = (next(20), next(10));
                (x, y, 1 + next(37 - x), 1 + next(19 - y))
            };
            let _ = f.apply(&body, x, y, w, h);
            refined = refined.max(f.decoder.cache.total_insertions);
        }
        assert!(refined > 2, "the ring filled across rounds");
    }
}
