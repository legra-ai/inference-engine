//! Compressed blocks of sorted keys.
//!
//! A block holds each field as a column. The class bits of an identifier are a
//! column of their own, since they rarely change within a block and would widen
//! every packed number. A column takes the smallest of four forms: one constant,
//! numbers above a minimum, differences from the previous number, or runs of equal
//! numbers. Numbers are bit-packed in groups of 128, so one outlier widens only
//! its own group.
use super::key::Key;
use crate::cli::id::CLASS_BITS;
use std::{
    io,
    sync::{Mutex, PoisonError},
};

/// Rows of a full block.
pub(super) const BLOCK_ROWS: usize = 4096;
const GROUP: usize = 128;
/// Zero bytes after the last packed number, which let a number be read as part of
/// one 64-bit word.
const PADDING: usize = 8;

fn malformed() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "malformed scratch block")
}

#[derive(Clone, Copy)]
#[repr(u8)]
enum Form {
    Constant,
    Above,
    Differences,
    Runs,
}

const fn width(largest: u64) -> u32 {
    u64::BITS - largest.leading_zeros()
}
const fn zigzag(n: i64) -> u64 {
    ((n << 1) ^ (n >> 63)) as u64
}
const fn unzigzag(n: u64) -> i64 {
    ((n >> 1) as i64) ^ -((n & 1) as i64)
}
const fn varint_len(n: u64) -> usize {
    let bits = width(n);
    if bits == 0 {
        1
    } else {
        bits.div_ceil(7) as usize
    }
}

/// Appends to one encoded block.
struct Writer<'a>(&'a mut Vec<u8>);
impl Writer<'_> {
    fn varint(&mut self, mut n: u64) {
        while n >= 0x80 {
            self.0.push(n as u8 | 0x80);
            n >>= 7;
        }
        self.0.push(n as u8);
    }
    fn packed(&mut self, numbers: impl Iterator<Item = u64>, width: u32) {
        let (mut word, mut used) = (0_u128, 0_u32);
        for number in numbers {
            word |= u128::from(number) << used;
            used += width;
            while used >= 32 {
                self.0.extend_from_slice(&(word as u32).to_le_bytes());
                word >>= 32;
                used -= 32;
            }
        }
        let rest = used.div_ceil(8) as usize;
        self.0
            .extend_from_slice(&(word as u32).to_le_bytes()[..rest]);
    }
    fn column(&mut self, column: &[u64], scratch: &mut Scratch) {
        let first = column[0];
        if column.iter().all(|n| *n == first) {
            self.0.push(Form::Constant as u8);
            self.varint(first);
            return;
        }
        scratch.values.clear();
        scratch.lengths.clear();
        for part in column.chunk_by(|a, b| a == b) {
            scratch.values.push(part[0]);
            scratch.lengths.push(part.len() as u64);
        }
        let flat = Sizes::of(column);
        if scratch.values.len() * 3 < column.len() {
            let runs = Sizes::of(&scratch.values).least() + Sizes::of(&scratch.lengths).above;
            if runs < flat.least() {
                self.0.push(Form::Runs as u8);
                self.varint(scratch.values.len() as u64);
                self.numbers(&scratch.values, Sizes::of(&scratch.values));
                self.numbers(&scratch.lengths, Sizes::of(&scratch.lengths));
                return;
            }
        }
        self.numbers(column, flat);
    }
    fn numbers(&mut self, column: &[u64], sizes: Sizes) {
        if sizes.above <= sizes.differences {
            self.0.push(Form::Above as u8);
            for group in column.chunks(GROUP) {
                let (least, bits) = Sizes::above(group);
                self.varint(least);
                self.0.push(bits as u8);
                self.packed(group.iter().map(|n| n - least), bits);
            }
        } else {
            self.0.push(Form::Differences as u8);
            self.varint(column[0]);
            for (group, _) in Sizes::difference_groups(column) {
                let (least, bits) = Sizes::differences(group);
                self.varint(zigzag(least));
                self.0.push(bits as u8);
                let steps = group.windows(2).map(|w| w[1].wrapping_sub(w[0]) as i64);
                self.packed(steps.map(|d| (d - least) as u64), bits);
            }
        }
    }
}
#[derive(Default)]
struct Scratch {
    values: Vec<u64>,
    lengths: Vec<u64>,
}
/// Bytes that a column takes in each packed form.
#[derive(Clone, Copy)]
struct Sizes {
    above: usize,
    differences: usize,
}
impl Sizes {
    fn of(column: &[u64]) -> Self {
        let packed = |count: usize, bits: u32| (count * bits as usize).div_ceil(8);
        let above = column.chunks(GROUP).map(|group| {
            let (least, bits) = Self::above(group);
            varint_len(least) + 1 + packed(group.len(), bits)
        });
        let differences = Self::difference_groups(column).map(|(group, count)| {
            let (least, bits) = Self::differences(group);
            varint_len(zigzag(least)) + 1 + packed(count, bits)
        });
        Self {
            above: above.sum(),
            differences: varint_len(column[0]) + differences.sum::<usize>(),
        }
    }
    fn least(self) -> usize {
        self.above.min(self.differences)
    }
    fn above(group: &[u64]) -> (u64, u32) {
        let (least, most) = group
            .iter()
            .fold((u64::MAX, 0), |(a, b), n| (a.min(*n), b.max(*n)));
        (least, width(most - least))
    }
    /// Groups of numbers that each start with the last one of the group before,
    /// and how many differences each has.
    fn difference_groups(column: &[u64]) -> impl Iterator<Item = (&[u64], usize)> {
        (0..column.len() - 1).step_by(GROUP).map(|start| {
            let group = &column[start..column.len().min(start + GROUP + 1)];
            (group, group.len() - 1)
        })
    }
    fn differences(group: &[u64]) -> (i64, u32) {
        let steps = group.windows(2).map(|w| w[1].wrapping_sub(w[0]) as i64);
        let (least, most) = steps.fold((i64::MAX, i64::MIN), |(a, b), d| (a.min(d), b.max(d)));
        (least, width((most - least) as u64))
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl Reader<'_> {
    fn byte(&mut self) -> io::Result<u8> {
        let byte = *self.bytes.get(self.at).ok_or_else(malformed)?;
        self.at += 1;
        Ok(byte)
    }
    fn varint(&mut self) -> io::Result<u64> {
        let mut n = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            n |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Ok(n);
            }
        }
        Err(malformed())
    }
    fn packed(&mut self, count: usize, bits: u32, mut each: impl FnMut(u64)) -> io::Result<()> {
        if bits > 56 {
            return Err(malformed());
        }
        if bits == 0 {
            (0..count).for_each(|_| each(0));
            return Ok(());
        }
        let length = (count * bits as usize).div_ceil(8);
        let part = self
            .bytes
            .get(self.at..self.at + length + PADDING)
            .ok_or_else(malformed)?;
        let mask = (1_u64 << bits) - 1;
        let mut bit = 0_usize;
        for _ in 0..count {
            let start = bit / 8;
            let word: [u8; 8] = part[start..start + 8].try_into().expect("eight bytes");
            each((u64::from_le_bytes(word) >> (bit % 8)) & mask);
            bit += bits as usize;
        }
        self.at += length;
        Ok(())
    }
    fn column(&mut self, rows: usize, out: &mut Vec<u64>, scratch: &mut Scratch) -> io::Result<()> {
        out.clear();
        let form = self.byte()?;
        if form == Form::Constant as u8 {
            let value = self.varint()?;
            out.resize(rows, value);
        } else if form == Form::Runs as u8 {
            let runs = self.varint()? as usize;
            if runs > rows {
                return Err(malformed());
            }
            let (values, lengths) = (&mut scratch.values, &mut scratch.lengths);
            let form = self.byte()?;
            self.numbers(form, runs, values)?;
            let form = self.byte()?;
            self.numbers(form, runs, lengths)?;
            for (value, length) in values.iter().zip(&*lengths) {
                let end = out.len() + *length as usize;
                if end > rows {
                    return Err(malformed());
                }
                out.resize(end, *value);
            }
        } else {
            self.numbers(form, rows, out)?;
        }
        if out.len() == rows {
            Ok(())
        } else {
            Err(malformed())
        }
    }
    fn numbers(&mut self, form: u8, count: usize, out: &mut Vec<u64>) -> io::Result<()> {
        out.clear();
        if form == Form::Above as u8 {
            while out.len() < count {
                let least = self.varint()?;
                let bits = u32::from(self.byte()?);
                let group = GROUP.min(count - out.len());
                self.packed(group, bits, |n| out.push(least.wrapping_add(n)))?;
            }
        } else if form == Form::Differences as u8 {
            let mut last = self.varint()?;
            out.push(last);
            while out.len() < count {
                let least = unzigzag(self.varint()?) as u64;
                let bits = u32::from(self.byte()?);
                let group = GROUP.min(count - out.len());
                self.packed(group, bits, |n| {
                    last = last.wrapping_add(least).wrapping_add(n);
                    out.push(last);
                })?;
            }
        } else {
            return Err(malformed());
        }
        Ok(())
    }
}

const CLASS_MASK: u64 = (1 << CLASS_BITS) - 1;

/// Reused buffers for encoding and decoding.
#[derive(Default)]
pub(super) struct Codec {
    columns: [Vec<u64>; 5],
    scratch: Scratch,
}
impl Codec {
    /// Encode at least one and at most [`BLOCK_ROWS`] sorted keys.
    pub fn encode(&mut self, keys: &[Key], out: &mut Vec<u8>) {
        for column in &mut self.columns {
            column.clear();
        }
        let [a, b, b_class, c, c_class] = &mut self.columns;
        for key in keys {
            let [x, y, z] = key.fields();
            a.push(x);
            b.push(y >> CLASS_BITS);
            b_class.push(y & CLASS_MASK);
            c.push(z >> CLASS_BITS);
            c_class.push(z & CLASS_MASK);
        }
        out.clear();
        let mut writer = Writer(out);
        writer.varint(keys.len() as u64);
        for column in &self.columns {
            writer.column(column, &mut self.scratch);
        }
        out.extend_from_slice(&[0; PADDING]);
    }
    /// Replace `out` with the keys of a block.
    pub fn decode(&mut self, bytes: &[u8], out: &mut Vec<Key>) -> io::Result<()> {
        let mut reader = Reader { bytes, at: 0 };
        let rows = reader.varint()? as usize;
        if rows > BLOCK_ROWS {
            return Err(malformed());
        }
        for column in &mut self.columns {
            reader.column(rows, column, &mut self.scratch)?;
        }
        let [a, b, b_class, c, c_class] = &self.columns;
        out.clear();
        out.extend(
            a.iter()
                .zip(b.iter().zip(b_class))
                .zip(c.iter().zip(c_class))
                .map(|((a, (b, bc)), (c, cc))| {
                    Key::pack([*a, b << CLASS_BITS | bc, c << CLASS_BITS | cc])
                }),
        );
        Ok(())
    }
}

/// Decoding buffers, so that an idle cursor keeps only its rows.
#[derive(Default)]
pub(super) struct Codecs {
    // bounded: one per worker that decodes at the same time.
    idle: Mutex<Vec<Codec>>,
}
impl Codecs {
    fn idle(&self) -> std::sync::MutexGuard<'_, Vec<Codec>> {
        self.idle.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn decode(&self, bytes: &[u8], keys: &mut Vec<Key>) -> io::Result<()> {
        let idle = self.idle().pop();
        let mut codec = idle.unwrap_or_default();
        let decoded = codec.decode(bytes, keys);
        self.idle().push(codec);
        decoded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A small generator is enough here and keeps the cases reproducible.
    fn random(state: &mut u64) -> u64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state
    }
    #[test]
    fn blocks_of_every_shape_read_back() {
        let mut state = 0x9e37_79b9_7f4a_7c15;
        let mut codec = Codec::default();
        let (mut bytes, mut read) = (Vec::new(), Vec::new());
        for case in 0..600 {
            let rows = [1, 2, 127, 128, 129, 130, 1000, BLOCK_ROWS][case % 8];
            let bits: [u32; 3] =
                std::array::from_fn(|_| [0, 1, 7, 20, 40][random(&mut state) as usize % 5]);
            let mut keys: Vec<_> = (0..rows)
                .map(|_| Key::pack(bits.map(|b| random(&mut state) & ((1 << b) - 1))))
                .collect();
            keys.sort_unstable();
            codec.encode(&keys, &mut bytes);
            codec.decode(&bytes, &mut read).unwrap();
            assert_eq!(read, keys, "case {case}");
            // The padding alone holds nothing, so losing it is no error by itself.
            let content = bytes.len() - PADDING;
            for cut in [0, 1, content / 2, content - 1] {
                assert!(codec.decode(&bytes[..cut], &mut read).is_err());
            }
        }
    }
    #[test]
    fn repeating_fields_take_almost_no_space() {
        let keys: Vec<_> = (0..BLOCK_ROWS as u64)
            .map(|n| Key::pack([64, 128, (1000 + 3 * n) << CLASS_BITS]))
            .collect();
        let mut bytes = Vec::new();
        Codec::default().encode(&keys, &mut bytes);
        assert!(bytes.len() < 200, "{}", bytes.len());
    }
}
