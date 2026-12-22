use serde::{Deserialize, Serialize};

/// Bounds on a text that nobody checked before.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyntaxLimits {
    text_bytes: usize,
    term_bytes: usize,
    nesting: usize,
}
impl SyntaxLimits {
    /// The deepest nesting that any limit allows, so that reading a text cannot
    /// use up a stack of 2 MiB, which is what a new thread has.
    pub const MAX_NESTING: usize = 32;

    /// 16 MiB of text, 512 MiB of terms after shorthand is written out, and
    /// the nesting of [`Self::MAX_NESTING`].
    #[must_use]
    pub const fn standard() -> Self {
        Self {
            text_bytes: 16 << 20,
            term_bytes: 512 << 20,
            nesting: Self::MAX_NESTING,
        }
    }
    /// Accept texts of up to this many bytes.
    #[must_use]
    pub const fn with_text_bytes(mut self, bytes: usize) -> Self {
        self.text_bytes = bytes;
        self
    }
    /// Accept up to about this many bytes of terms, counted after prefixes, base and
    /// lists of objects are written out. A short text can repeat a long term often.
    #[must_use]
    pub const fn with_term_bytes(mut self, bytes: usize) -> Self {
        self.term_bytes = bytes;
        self
    }
    /// Accept expressions, terms and paths nested this deep, but never deeper than
    /// [`Self::MAX_NESTING`]. Operators without parentheses, as in a long sum, can go
    /// twice as deep.
    #[must_use]
    pub const fn with_nesting(mut self, levels: usize) -> Self {
        self.nesting = if levels < Self::MAX_NESTING {
            levels
        } else {
            Self::MAX_NESTING
        };
        self
    }
    /// The longest text, in bytes.
    #[must_use]
    pub const fn text_bytes(&self) -> usize {
        self.text_bytes
    }
    /// The most bytes of terms, with shorthand written out.
    #[must_use]
    pub const fn term_bytes(&self) -> usize {
        self.term_bytes
    }
    /// The deepest nesting.
    #[must_use]
    pub const fn nesting(&self) -> usize {
        if self.nesting < Self::MAX_NESTING {
            self.nesting
        } else {
            Self::MAX_NESTING
        }
    }
}
impl Default for SyntaxLimits {
    fn default() -> Self {
        Self::standard()
    }
}
