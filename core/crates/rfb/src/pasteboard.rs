use flate2::{Compress, Compression, FlushCompress, Status};
use zeroize::{Zeroize, Zeroizing};

use crate::wire::Reader;
use crate::{Error, zlib};

// Either end of Apple's pasteboard closes the connection on an archive larger than this,
// compressed or inflated.
pub const MAX_ARCHIVE: usize = 100 << 20;
pub const UTF8_TEXT: &str = "public.utf8-plain-text";
const MAX_NAME: usize = 1024;
const MAX_TAGS: usize = 64;
const MAX_TAG: usize = 4096;
const MAX_FLAVORS: usize = 1 << 16;

// A flavor without data is a promise: the Mac asks for its data with MiscStatus 3.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Flavor {
    pub name: String,
    pub tags: Vec<(Vec<u8>, Vec<u8>)>,
    pub data: Vec<u8>,
}

// An item with no flavors clears the pasteboard.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    pub flavors: Vec<Flavor>,
}

impl Item {
    pub fn text(text: &str) -> Self {
        if text.is_empty() {
            return Self::default();
        }
        Self {
            flavors: vec![Flavor {
                name: UTF8_TEXT.to_owned(),
                tags: Vec::new(),
                data: text.as_bytes().to_vec(),
            }],
        }
    }

    pub fn flavor(&self, name: &str) -> Option<&Flavor> {
        self.flavors.iter().find(|flavor| flavor.name == name)
    }
}

// The Mac's answer to a fetch (0x0b), or what it sends unasked while it holds promised data.
#[derive(Clone, PartialEq, Eq)]
pub struct PasteboardReply {
    pub promises: bool,
    pub tag: u32,
    pub uncompressed_len: u32,
    pub compressed: Vec<u8>,
}

impl std::fmt::Debug for PasteboardReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasteboardReply")
            .field("promises", &self.promises)
            .field("tag", &self.tag)
            .field("uncompressed_len", &self.uncompressed_len)
            .field("compressed_len", &self.compressed.len())
            .finish()
    }
}

impl Drop for PasteboardReply {
    fn drop(&mut self) {
        self.compressed.zeroize();
    }
}

impl PasteboardReply {
    pub(crate) fn parse(message: &[u8]) -> Result<Self, Error> {
        let mut reader = Reader::new(message);
        reader.take(2, "a pasteboard reply")?;
        let promises = reader.u8("a pasteboard reply")? & 1 != 0;
        reader.take(1, "a pasteboard reply")?;
        let tag = reader.u32("a pasteboard reply")?;
        let uncompressed_len = reader.u32("a pasteboard reply")?;
        let compressed_len = reader.u32("a pasteboard reply")? as usize;
        let compressed = reader.take(compressed_len, "a pasteboard reply")?.to_vec();
        Ok(Self {
            promises,
            tag,
            uncompressed_len,
            compressed,
        })
    }

    pub fn archive(&self) -> Result<Zeroizing<Vec<u8>>, Error> {
        let len = self.uncompressed_len as usize;
        if len > MAX_ARCHIVE {
            return Err(Error::protocol(format!(
                "the Mac's pasteboard claims {len} bytes"
            )));
        }
        if len == 0 {
            return Ok(Zeroizing::new(Vec::new()));
        }
        zlib::inflate_independent(&self.compressed, len, "the Mac's pasteboard").map(Zeroizing::new)
    }

    pub fn items(&self) -> Result<Vec<Item>, Error> {
        parse_archive(&self.archive()?)
    }
}

// Asks for the Mac's pasteboard; `tag` comes back in the reply. With `promises_only` the Mac
// sends the flavors without their data, which it honours only while AutoPasteboard watches.
pub fn fetch(promises_only: bool, tag: u32) -> [u8; 8] {
    let mut out = [0x0b, u8::from(promises_only), 0, 0, 0, 0, 0, 0];
    out[4..].copy_from_slice(&tag.to_be_bytes());
    out
}

// Puts `items` on the Mac's pasteboard, or promises them when `promises` is set and their
// flavors carry no data.
pub fn send(items: &[Item], promises: bool) -> Result<Vec<u8>, Error> {
    let archive = encode_archive(items);
    if archive.len() > MAX_ARCHIVE {
        return Err(Error::InvalidInput(
            "a pasteboard archive is at most 100 MiB",
        ));
    }
    let compressed = deflate(&archive)?;
    if compressed.len() > MAX_ARCHIVE {
        return Err(Error::InvalidInput(
            "a pasteboard archive is at most 100 MiB",
        ));
    }
    let mut out = Vec::with_capacity(16 + compressed.len());
    out.extend_from_slice(&[0x1f, 0, u8::from(promises), 0, 0, 0, 0, 0]);
    out.extend_from_slice(&(archive.len() as u32).to_be_bytes());
    out.extend_from_slice(&(compressed.len() as u32).to_be_bytes());
    out.extend_from_slice(&compressed);
    Ok(out)
}

// A run of items, each a flavor count and its flavors; a flavor is a counted name, a reserved
// word, a count of counted key and value tags, and counted data. Every count is a big-endian u32.
pub fn encode_archive(items: &[Item]) -> Vec<u8> {
    fn put_counted(out: &mut Vec<u8>, bytes: &[u8]) {
        out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        out.extend_from_slice(bytes);
    }
    let mut out = Vec::new();
    for item in items {
        out.extend_from_slice(&(item.flavors.len() as u32).to_be_bytes());
        for flavor in &item.flavors {
            put_counted(&mut out, flavor.name.as_bytes());
            out.extend_from_slice(&[0; 4]);
            out.extend_from_slice(&(flavor.tags.len() as u32).to_be_bytes());
            for (key, value) in &flavor.tags {
                put_counted(&mut out, key);
                put_counted(&mut out, value);
            }
            put_counted(&mut out, &flavor.data);
        }
    }
    out
}

pub fn parse_archive(archive: &[u8]) -> Result<Vec<Item>, Error> {
    const WHAT: &str = "the pasteboard archive";
    let mut reader = Reader::new(archive);
    let mut items = Vec::new();
    let mut flavors_total = 0usize;
    while reader.remaining() > 0 {
        let count = reader.u32(WHAT)? as usize;
        // Every flavor takes at least 16 bytes, so a count can promise no more than that. An
        // item takes 4, so a cap keeps an archive of empty items from taking far more memory
        // than its own size.
        flavors_total += count.max(1);
        if count > reader.remaining() / 16 || flavors_total > MAX_FLAVORS {
            return Err(Error::protocol(format!(
                "{WHAT} holds too many items or flavors"
            )));
        }
        let mut flavors = Vec::with_capacity(count);
        for _ in 0..count {
            let name = counted(&mut reader, MAX_NAME, WHAT)?;
            reader.take(4, WHAT)?;
            let tag_count = reader.u32(WHAT)? as usize;
            if tag_count > MAX_TAGS {
                return Err(Error::protocol(format!("{WHAT} claims {tag_count} tags")));
            }
            let mut tags = Vec::with_capacity(tag_count);
            for _ in 0..tag_count {
                let key = counted(&mut reader, MAX_TAG, WHAT)?.to_vec();
                let value = counted(&mut reader, MAX_TAG, WHAT)?.to_vec();
                tags.push((key, value));
            }
            let data = counted(&mut reader, MAX_ARCHIVE, WHAT)?.to_vec();
            flavors.push(Flavor {
                name: String::from_utf8_lossy(name).into_owned(),
                tags,
                data,
            });
        }
        items.push(Item { flavors });
    }
    Ok(items)
}

fn counted<'a>(reader: &mut Reader<'a>, max: usize, what: &str) -> Result<&'a [u8], Error> {
    let len = reader.u32(what)? as usize;
    if len > max {
        return Err(Error::protocol(format!("{what} has a {len}-byte field")));
    }
    reader.take(len, what)
}

// Level 9 with one sync flush, as both of Apple's ends write it.
fn deflate(data: &[u8]) -> Result<Vec<u8>, Error> {
    let mut compress = Compress::new(Compression::best(), true);
    let mut out = Vec::with_capacity(data.len() / 2 + 64);
    loop {
        let consumed = compress.total_in() as usize;
        if out.capacity() - out.len() < 64 {
            out.reserve(out.capacity().max(1024));
        }
        let status = compress
            .compress_vec(&data[consumed..], &mut out, FlushCompress::Sync)
            .map_err(|_| Error::InvalidInput("the pasteboard archive could not be compressed"))?;
        let done = compress.total_in() as usize == data.len() && out.len() < out.capacity();
        if done || status == Status::StreamEnd {
            return Ok(out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Item> {
        vec![
            Item {
                flavors: vec![
                    Flavor {
                        name: UTF8_TEXT.into(),
                        tags: vec![(b"public.mime-type".to_vec(), b"text/plain".to_vec())],
                        data: "Příliš žluťoučký kůň".as_bytes().to_vec(),
                    },
                    Flavor {
                        name: "public.png".into(),
                        tags: vec![],
                        data: vec![],
                    },
                ],
            },
            Item::default(),
        ]
    }

    #[test]
    fn an_archive_reads_back_and_has_the_documented_layout() {
        let items = sample();
        let archive = encode_archive(&items);
        assert_eq!(&archive[..4], &[0, 0, 0, 2]);
        assert_eq!(&archive[4..8], &[0, 0, 0, 22]);
        assert_eq!(&archive[8..30], UTF8_TEXT.as_bytes());
        assert_eq!(&archive[30..38], &[0, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(parse_archive(&archive).unwrap(), items);
        assert_eq!(encode_archive(&[Item::text("")]), [0, 0, 0, 0]);
        assert!(parse_archive(&archive[..archive.len() - 1]).is_err());
        assert!(parse_archive(&[0xff, 0xff, 0xff, 0xff]).is_err());
        assert_eq!(
            parse_archive(&vec![0; 4 * MAX_FLAVORS]).unwrap().len(),
            MAX_FLAVORS
        );
        assert!(parse_archive(&vec![0; 4 * (MAX_FLAVORS + 1)]).is_err());
    }

    #[test]
    fn a_send_and_a_reply_carry_the_same_archive() {
        let items = sample();
        let message = send(&items, true).unwrap();
        assert_eq!(&message[..8], &[0x1f, 0, 1, 0, 0, 0, 0, 0]);
        let reply = PasteboardReply::parse(&message).unwrap();
        assert!(reply.promises);
        assert_eq!(
            reply.uncompressed_len as usize,
            encode_archive(&items).len()
        );
        assert_eq!(reply.items().unwrap(), items);
        assert_eq!(fetch(true, 0x01020304), [0x0b, 1, 0, 0, 1, 2, 3, 4]);
        assert_eq!(fetch(false, 0), [0x0b, 0, 0, 0, 0, 0, 0, 0]);
        let large = vec![Item::text(&"a".repeat(300_000))];
        let reply = PasteboardReply::parse(&send(&large, false).unwrap()).unwrap();
        assert_eq!(reply.items().unwrap(), large);
    }

    #[test]
    fn a_reply_that_lies_about_its_size_is_refused() {
        let mut message = send(&sample(), false).unwrap();
        message[11] ^= 1;
        assert!(PasteboardReply::parse(&message).unwrap().archive().is_err());
        let empty = PasteboardReply {
            promises: false,
            tag: 0,
            uncompressed_len: 0,
            compressed: vec![2, 0],
        };
        assert_eq!(empty.items().unwrap(), vec![]);
    }
}
