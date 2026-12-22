use flate2::{Decompress, FlushDecompress, Status};
use zeroize::Zeroizing;

use crate::Error;

// One deflate stream that rectangles continue, each flushed at its end and never finished.
pub(crate) struct Inflater {
    stream: Decompress,
    used: bool,
}

impl Inflater {
    pub(crate) fn new() -> Self {
        Self {
            stream: Decompress::new(true),
            used: false,
        }
    }

    pub(crate) fn is_used(&self) -> bool {
        self.used
    }

    // Inflates one rectangle's chunk into exactly `out`: a chunk that holds less, or more, or
    // bytes past its flush, is an error, since the stream cannot be followed after it.
    pub(crate) fn inflate_exact(
        &mut self,
        chunk: &[u8],
        out: &mut [u8],
        what: &str,
    ) -> Result<(), Error> {
        self.used = true;
        let mut input = chunk;
        let mut filled = 0;
        while filled < out.len() {
            let (read, written, status) = self.step(input, &mut out[filled..], what)?;
            input = &input[read..];
            filled += written;
            if filled < out.len() && (status == Status::StreamEnd || (read == 0 && written == 0)) {
                return Err(Error::protocol(format!(
                    "{what} inflates to {filled} of its {} bytes",
                    out.len()
                )));
            }
        }
        let mut probe = [0u8; 1];
        while !input.is_empty() {
            let (read, written, _) = self.step(input, &mut probe, what)?;
            if written != 0 {
                return Err(Error::protocol(format!(
                    "{what} inflates to more than its {} bytes",
                    out.len()
                )));
            }
            if read == 0 {
                return Err(Error::protocol(format!(
                    "{what} carries {} bytes past its pixels",
                    input.len()
                )));
            }
            input = &input[read..];
        }
        Ok(())
    }

    fn step(
        &mut self,
        input: &[u8],
        out: &mut [u8],
        what: &str,
    ) -> Result<(usize, usize, Status), Error> {
        let (before_in, before_out) = (self.stream.total_in(), self.stream.total_out());
        let status = self
            .stream
            .decompress(input, out, FlushDecompress::Sync)
            .map_err(|error| Error::protocol(format!("{what} does not inflate: {error}")))?;
        Ok((
            (self.stream.total_in() - before_in) as usize,
            (self.stream.total_out() - before_out) as usize,
            status,
        ))
    }
}

// A stream of its own, such as a cursor's or a pasteboard archive's, that must inflate to `len`.
// What a failed inflate wrote is overwritten too: it may be part of the pasteboard.
pub(crate) fn inflate_independent(chunk: &[u8], len: usize, what: &str) -> Result<Vec<u8>, Error> {
    let mut out = Zeroizing::new(vec![0u8; len]);
    Inflater::new().inflate_exact(chunk, &mut out, what)?;
    Ok(std::mem::take(&mut *out))
}

// Whether `chunk` opens with a zlib header: what a Mac that restarted its stream would send.
pub(crate) fn starts_a_stream(chunk: &[u8]) -> bool {
    match chunk {
        [cmf, flg, ..] => {
            cmf & 0x0f == 8
                && cmf >> 4 <= 7
                && flg & 0x20 == 0
                && (u16::from(*cmf) << 8 | u16::from(*flg)) % 31 == 0
        }
        _ => false,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use flate2::{Compress, Compression, FlushCompress};

    use super::*;

    // The Mac's side: one stream, each chunk flushed with a sync flush.
    pub(crate) struct Deflater(Compress);

    impl Deflater {
        pub(crate) fn new(level: u32) -> Self {
            Self(Compress::new(Compression::new(level), true))
        }

        pub(crate) fn chunk(&mut self, data: &[u8]) -> Vec<u8> {
            let mut out = Vec::with_capacity(data.len() + 1024);
            let start = self.0.total_in();
            loop {
                let consumed = (self.0.total_in() - start) as usize;
                out.reserve(1024);
                self.0
                    .compress_vec(&data[consumed..], &mut out, FlushCompress::Sync)
                    .unwrap();
                if (self.0.total_in() - start) as usize == data.len() && out.len() < out.capacity()
                {
                    return out;
                }
            }
        }
    }

    #[test]
    fn follows_one_stream_across_chunks() {
        let mut mac = Deflater::new(1);
        let first: Vec<u8> = (0..5000u32).map(|i| (i % 7) as u8).collect();
        let second: Vec<u8> = (0..3000u32).map(|i| (i % 5) as u8).collect();
        let (a, b) = (mac.chunk(&first), mac.chunk(&second));
        assert!(starts_a_stream(&a));
        assert!(!starts_a_stream(&b));
        let mut inflater = Inflater::new();
        let mut out = vec![0u8; first.len()];
        inflater.inflate_exact(&a, &mut out, "a").unwrap();
        assert_eq!(out, first);
        let mut out = vec![0u8; second.len()];
        inflater.inflate_exact(&b, &mut out, "b").unwrap();
        assert_eq!(out, second);
        assert!(Inflater::new().inflate_exact(&b, &mut out, "b").is_err());
    }

    #[test]
    fn a_chunk_that_continues_a_stream_never_opens_like_a_new_one() {
        let mut state = 1u64;
        let mut byte = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 56) as u8
        };
        for level in [1, 6, 9] {
            let mut mac = Deflater::new(level);
            for round in 0..300 {
                let len = 1 + usize::from(byte()) * (round % 7 + 1);
                let data: Vec<u8> = match round % 3 {
                    0 => (0..len).map(|_| byte()).collect(),
                    1 => vec![byte(); len],
                    _ => (0..len).map(|i| (i % 13) as u8 ^ byte() & 1).collect(),
                };
                let chunk = mac.chunk(&data);
                assert_eq!(
                    starts_a_stream(&chunk),
                    round == 0,
                    "level {level} round {round}"
                );
            }
        }
    }

    #[test]
    fn refuses_a_chunk_of_the_wrong_size() {
        let data = vec![9u8; 4000];
        let chunk = Deflater::new(6).chunk(&data);
        let mut short = vec![0u8; 3999];
        assert!(
            Inflater::new()
                .inflate_exact(&chunk, &mut short, "x")
                .is_err()
        );
        let mut long = vec![0u8; 4001];
        assert!(
            Inflater::new()
                .inflate_exact(&chunk, &mut long, "x")
                .is_err()
        );
        let mut extra = chunk.clone();
        extra.extend_from_slice(&Deflater::new(6).chunk(&[1]));
        assert!(
            Inflater::new()
                .inflate_exact(&extra, &mut vec![0u8; 4000], "x")
                .is_err()
        );
        assert_eq!(inflate_independent(&chunk, 4000, "x").unwrap(), data);
    }
}
