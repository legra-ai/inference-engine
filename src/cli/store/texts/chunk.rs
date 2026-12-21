//! How some neighbouring texts are encoded together.
use super::malformed;
use std::io;

pub(super) const CHUNK_TERMS: usize = 16;
const REFERENCES: usize = 3;

/// Decoded texts of one chunk.
#[derive(Default)]
pub(super) struct Chunk {
    bytes: Vec<u8>,
    ends: Vec<u32>,
}
impl Chunk {
    pub(super) fn clear(&mut self) {
        self.bytes.clear();
        self.ends.clear();
    }
    pub(super) fn len(&self) -> usize {
        self.ends.len()
    }
    fn get(&self, index: usize) -> &[u8] {
        let start = if index == 0 { 0 } else { self.ends[index - 1] };
        &self.bytes[start as usize..self.ends[index] as usize]
    }
    fn push(&mut self, text: &[u8]) {
        self.bytes.extend_from_slice(text);
        self.ends.push(self.bytes.len() as u32);
    }
    /// Append the short form of a text to `heads` and `rests`, and the text to this
    /// chunk. The heads of a chunk come first, so that few cache lines are read to
    /// find one text.
    pub(super) fn encode(&mut self, text: &[u8], heads: &mut Vec<u8>, rests: &mut Vec<u8>) {
        let (mut best, mut shared) = (0, 0);
        for back in 0..REFERENCES.min(self.len()) {
            let other = self.get(self.len() - 1 - back);
            let same = other.iter().zip(text).take_while(|(a, b)| a == b).count();
            if same > shared {
                (best, shared) = (back, same);
            }
        }
        varint(heads, (shared * REFERENCES + best) as u64);
        varint(heads, (text.len() - shared) as u64);
        rests.extend_from_slice(&text[shared..]);
        self.push(text);
    }
}

/// How one text of a chunk is stored.
#[derive(Clone, Copy, Default)]
struct Piece {
    /// Bytes shared with the text that comes `back` texts before.
    shared: u32,
    back: u32,
    /// Where the other bytes are in the chunk.
    start: u32,
    length: u32,
}
/// Where the parts of the texts of one chunk are.
#[derive(Default)]
pub(super) struct Pieces {
    pieces: [Piece; CHUNK_TERMS],
    pub(super) count: usize,
}
impl Pieces {
    pub(super) fn read(data: &[u8], count: usize) -> io::Result<Self> {
        let mut this = Self {
            count,
            ..Self::default()
        };
        let mut at = 0;
        for piece in &mut this.pieces[..count] {
            let head = read_varint(data, &mut at)? as usize;
            *piece = Piece {
                shared: (head / REFERENCES) as u32,
                back: (head % REFERENCES) as u32 + 1,
                start: 0,
                length: read_varint(data, &mut at)? as u32,
            };
        }
        for piece in &mut this.pieces[..count] {
            piece.start = at as u32;
            at += piece.length as usize;
        }
        if at == data.len() {
            Ok(this)
        } else {
            Err(malformed())
        }
    }
    /// Build one text. Its prefix is a part of an earlier one, whose own prefix can
    /// be a part of one before that; each byte is copied once.
    pub(super) fn text(&self, data: &[u8], mut index: usize, out: &mut Vec<u8>) -> io::Result<()> {
        let last = self.pieces[..self.count].get(index).ok_or_else(malformed)?;
        let mut wanted = (last.shared + last.length) as usize;
        out.clear();
        out.resize(wanted, 0);
        while wanted > 0 {
            let piece = self.pieces[index];
            let shared = piece.shared as usize;
            if wanted > shared {
                let start = piece.start as usize;
                let count = wanted - shared;
                if count > piece.length as usize {
                    return Err(malformed());
                }
                out[shared..wanted].copy_from_slice(&data[start..start + count]);
                wanted = shared;
            }
            if wanted > 0 {
                index = index
                    .checked_sub(piece.back as usize)
                    .ok_or_else(malformed)?;
            }
        }
        Ok(())
    }
}
fn varint(out: &mut Vec<u8>, mut n: u64) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}
fn read_varint(data: &[u8], at: &mut usize) -> io::Result<u64> {
    let mut n = 0;
    for shift in (0..64).step_by(7) {
        let byte = *data.get(*at).ok_or_else(malformed)?;
        *at += 1;
        n |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Ok(n);
        }
    }
    Err(malformed())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_of_a_chunk_read_back_one_by_one() {
        let texts = [
            "<http://a/b1>",
            "<http://a/b1/c>",
            "",
            "\"x\"",
            "<http://a/b2>",
            "<http://a/b1/c/d>",
            "\"x y\"",
            "<http://a/b2>",
            "<http://z>",
            "\"é\"",
            "\"ê\"",
        ];
        let (mut chunk, mut data, mut rests) = (Chunk::default(), Vec::new(), Vec::new());
        for text in texts {
            chunk.encode(text.as_bytes(), &mut data, &mut rests);
        }
        data.append(&mut rests);
        let pieces = Pieces::read(&data, texts.len()).unwrap();
        let mut out = Vec::new();
        for (index, text) in texts.iter().enumerate().rev() {
            pieces.text(&data, index, &mut out).unwrap();
            assert_eq!(out, text.as_bytes());
        }
        assert!(pieces.text(&data, texts.len(), &mut out).is_err());
        assert!(Pieces::read(&data[..data.len() - 1], texts.len()).is_err());
    }
}
