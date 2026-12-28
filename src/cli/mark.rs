//! The byte order mark that a UTF-8 document can start with.
use std::io::{self, Read};

/// The mark, which belongs to no statement.
const MARK: &[u8] = b"\xef\xbb\xbf";

/// The document without the mark that it starts with, if it has one.
///
/// It reads no further than what can still be a mark, because the next bytes of a pipe can
/// take long.
pub(super) fn after_mark<R: Read>(mut document: R) -> io::Result<impl Read> {
    // bounded: the length of the mark.
    let mut start = Vec::with_capacity(MARK.len());
    while start.len() < MARK.len() && MARK.starts_with(&start) {
        if document.by_ref().take(1).read_to_end(&mut start)? == 0 {
            break;
        }
    }
    if start == MARK {
        start.clear();
    }
    Ok(io::Cursor::new(start).chain(document))
}

#[cfg(test)]
mod tests {
    use super::after_mark;
    use std::io::{self, Read};

    /// Gives one byte at a time, and an interruption before each.
    struct Slow<'a>(&'a [u8], bool);
    impl Read for Slow<'_> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            self.1 = !self.1;
            if self.1 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let count = out.len().min(1);
            self.0.read(&mut out[..count])
        }
    }

    #[test]
    fn one_mark_is_skipped_in_whatever_pieces_it_arrives() {
        let cases: [(&[u8], &[u8]); 8] = [
            (b"", b""),
            (b"\xef\xbb\xbf", b""),
            (b"\xef\xbb\xbfab", b"ab"),
            (b"\xef\xbb\xbf\xef\xbb\xbfa", b"\xef\xbb\xbfa"),
            (b"a\xef\xbb\xbf", b"a\xef\xbb\xbf"),
            // The start of a mark is none.
            (b"\xef", b"\xef"),
            (b"\xef\xbb", b"\xef\xbb"),
            (b"\xef\xbba", b"\xef\xbba"),
        ];
        for (document, rest) in cases {
            let mut whole = Vec::new();
            after_mark(document)
                .unwrap()
                .read_to_end(&mut whole)
                .unwrap();
            assert_eq!(whole, rest, "{document:x?}");
            let mut pieces = Vec::new();
            let mut slow = after_mark(Slow(document, false)).unwrap();
            slow.read_to_end(&mut pieces).unwrap();
            assert_eq!(pieces, rest, "{document:x?} in pieces");
        }
    }
    #[test]
    fn no_more_is_read_than_can_be_a_mark() {
        let mut document: &[u8] = b"a line\n";
        drop(after_mark(&mut document).unwrap());
        assert_eq!(document, b" line\n");
    }
}
