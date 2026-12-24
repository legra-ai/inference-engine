//! Texts of terms in messages.
use std::fmt;

/// The start of a text, which can take a mebibyte.
pub(crate) struct Short<'a>(pub &'a str);
impl Short<'_> {
    const CHARACTERS: usize = 200;
}
impl fmt::Display for Short<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0.char_indices().nth(Self::CHARACTERS) {
            Some((end, _)) => write!(f, "{}...", &self.0[..end]),
            None => f.write_str(self.0),
        }
    }
}
