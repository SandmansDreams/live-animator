//! Taking files out of a zip, which is what Procreate's brushes are packed in. Nothing in it is trusted:
//! every place and length is checked, and a file can't unpack to more than there's room for.

use std::io::Read;

/// The most one file can unpack to. The pictures of real brushes take a few MB at most.
const ROOM: u64 = 64 << 20;

struct Entry {
    name: String,
    packed: bool,
    length: usize,
    at: usize,
}

pub struct Zip<'a> {
    bytes: &'a [u8],
    entries: Vec<Entry>,
}

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?).into())
}
fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?)).ok()
}

impl<'a> Zip<'a> {
    pub fn open(bytes: &'a [u8]) -> Option<Zip<'a>> {
        // The list of what's in it is found from the end, where there can be a comment too.
        let from = bytes.len().saturating_sub(22 + 0xffff);
        let end = from + bytes[from..].windows(4).rposition(|w| w == b"PK\x05\x06")?;
        let (count, mut at) = (u16_at(bytes, end + 10)?, u32_at(bytes, end + 16)?);
        let mut entries = Vec::new();
        for _ in 0..count {
            if bytes.get(at..at.checked_add(4)?)? != b"PK\x01\x02" {
                return None;
            }
            let [flags, method] = [u16_at(bytes, at + 8)?, u16_at(bytes, at + 10)?];
            let [name, extra, comment] = [u16_at(bytes, at + 28)?, u16_at(bytes, at + 30)?, u16_at(bytes, at + 32)?];
            let title = String::from_utf8_lossy(bytes.get(at + 46..at + 46 + name)?).into_owned();
            // Locked files, and ways of packing that no brush uses, are as good as not there.
            if flags & 1 == 0 && matches!(method, 0 | 8) {
                entries.push(Entry { name: title, packed: method == 8, length: u32_at(bytes, at + 20)?, at: u32_at(bytes, at + 42)? });
            }
            at += 46 + name + extra + comment;
        }
        Some(Zip { bytes, entries })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|e| e.name.as_str())
    }

    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let e = self.entries.iter().find(|e| e.name == name)?;
        let from = e.at.checked_add(30)?.checked_add(u16_at(self.bytes, e.at.checked_add(26)?)? + u16_at(self.bytes, e.at.checked_add(28)?)?)?;
        let held = self.bytes.get(from..from.checked_add(e.length)?)?;
        if !e.packed {
            return Some(held.to_vec());
        }
        let mut out = Vec::new();
        flate2::read::DeflateDecoder::new(held).take(ROOM + 1).read_to_end(&mut out).ok()?;
        (out.len() as u64 <= ROOM).then_some(out)
    }
}
