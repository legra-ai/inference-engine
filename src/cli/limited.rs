//! Reads inputs up to the number of bytes that the options allow.
use super::metadata::Fingerprint;
use std::{
    error::Error,
    fmt,
    io::{self, Read},
};

/// An input was longer than an option allows. It is no error in the input itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InputTooLong {
    /// More bytes than `--max-document-bytes`.
    Document(u64),
    /// More bytes in all inputs together than `--max-input-bytes`.
    Total(u64),
}
impl fmt::Display for InputTooLong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (limit, all, option) = match self {
            Self::Document(limit) => (limit, "", "--max-document-bytes"),
            Self::Total(limit) => (limit, " in all inputs together", "--max-input-bytes"),
        };
        write!(
            f,
            "more than {limit} bytes{all}, which is the limit of {option}"
        )
    }
}
impl Error for InputTooLong {}
impl From<InputTooLong> for io::Error {
    fn from(error: InputTooLong) -> Self {
        Self::other(error)
    }
}

/// A number of bytes, and how many of them are left.
#[derive(Clone, Copy)]
pub(super) struct Allowance {
    limit: u64,
    left: u64,
}
impl Allowance {
    pub const UNLIMITED: Self = Self::new(u64::MAX);

    pub const fn new(limit: u64) -> Self {
        Self { limit, left: limit }
    }
}

/// Reads one document within the limits, and describes its bytes.
pub(super) struct LimitedReader<'a> {
    inner: Box<dyn Read>,
    document: Allowance,
    total: &'a mut Allowance,
    fingerprint: Fingerprint,
}
impl<'a> LimitedReader<'a> {
    /// At most `document` bytes, which count for the `total` that all have together.
    pub fn new(
        inner: Box<dyn Read>,
        document: Allowance,
        total: &'a mut Allowance,
        fingerprint: Fingerprint,
    ) -> Self {
        Self {
            inner,
            document,
            total,
            fingerprint,
        }
    }
    pub fn into_fingerprint(self) -> Fingerprint {
        self.fingerprint
    }
    const fn exceeded(&self) -> InputTooLong {
        match self.document.left {
            0 => InputTooLong::Document(self.document.limit),
            _ => InputTooLong::Total(self.total.limit),
        }
    }
}
impl Read for LimitedReader<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let left = self.document.left.min(self.total.left);
        let max = (out.len() as u64).min(left) as usize;
        if max == 0 {
            // An input that ends exactly here is not too long.
            let mut byte = [0];
            return match self.inner.read(&mut byte)? {
                0 => Ok(0),
                _ => Err(self.exceeded().into()),
            };
        }
        let n = self.inner.read(&mut out[..max])?;
        self.document.left -= n as u64;
        self.total.left -= n as u64;
        self.fingerprint.update(&out[..n]);
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &'static [u8], document: u64, total: &mut Allowance) -> io::Result<Vec<u8>> {
        let document = Allowance::new(document);
        let inner = Box::new(text);
        let mut reader = LimitedReader::new(inner, document, total, Fingerprint::new(None));
        let mut read = Vec::new();
        reader.read_to_end(&mut read)?;
        Ok(read)
    }
    fn too_long(result: io::Result<Vec<u8>>) -> InputTooLong {
        let error = result.unwrap_err();
        *error.get_ref().unwrap().downcast_ref().unwrap()
    }

    #[test]
    fn the_type_of_the_error_says_which_limit_it_was() {
        let mut total = Allowance::new(7);
        assert_eq!(read(b"abc", 3, &mut total).unwrap(), b"abc");
        let error = too_long(read(b"abcd", 3, &mut total));
        assert_eq!(error, InputTooLong::Document(3));
        // One byte is left for all.
        let error = too_long(read(b"ab", 3, &mut total));
        assert_eq!(error, InputTooLong::Total(7));
        assert_eq!(read(b"", 3, &mut total).unwrap(), b"");
    }
}
