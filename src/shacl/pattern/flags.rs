use super::{PatternError, PatternProblem};

/// The value of `sh:flags`.
#[derive(Clone, Copy, Debug, Default)]
#[expect(clippy::struct_excessive_bools, reason = "XPath has independent flags")]
pub(super) struct Flags {
    /// `.` matches the end of a line as well.
    pub dot_all: bool,
    /// `^` and `$` match at every line.
    pub lines: bool,
    pub ignore_case: bool,
    /// Whitespace outside classes is left out.
    pub spaced: bool,
    /// Every character stands for itself.
    pub quoted: bool,
    /// Whether groups remember what they matched. No flag of XPath asks for that.
    pub capturing: bool,
}
impl Flags {
    pub fn parse(text: &str) -> Result<Self, PatternError> {
        let mut flags = Self::default();
        for flag in text.chars() {
            match flag {
                's' => flags.dot_all = true,
                'm' => flags.lines = true,
                'i' => flags.ignore_case = true,
                'x' => flags.spaced = true,
                'q' => flags.quoted = true,
                other => return Err(PatternError::whole(PatternProblem::UnknownFlag(other))),
            }
        }
        Ok(flags)
    }
}
