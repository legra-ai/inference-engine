//! What a shape is used for.

/// A shape in one of its two uses: to report what is wrong with a node, or only to decide whether
/// the node conforms, which a constraint of another shape or the condition of a rule asks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ShapeUse(u64);
impl ShapeUse {
    pub const fn reporting(place: usize) -> Self {
        Self(2 * place as u64)
    }
    pub const fn deciding(place: usize) -> Self {
        Self(2 * place as u64 + 1)
    }
    pub const fn from_number(number: u64) -> Self {
        Self(number)
    }
    pub const fn number(self) -> u64 {
        self.0
    }
    pub const fn place(self) -> usize {
        (self.0 / 2) as usize
    }
    pub const fn reports(self) -> bool {
        self.0.is_multiple_of(2)
    }
    /// Another shape in the same use.
    pub const fn beside(self, place: usize) -> Self {
        Self(2 * place as u64 + self.0 % 2)
    }
}
