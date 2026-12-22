//! The character classes of the SPARQL grammar.

/// Classes that the grammar defines for names.
pub(super) trait NameCharacter: Copy {
    /// `PN_CHARS_BASE`
    fn starts_prefix(self) -> bool;
    /// `PN_CHARS_U`
    fn starts_label(self) -> bool;
    /// `PN_CHARS`
    fn continues_name(self) -> bool;
    /// What `VARNAME` can start with.
    fn starts_variable(self) -> bool;
    /// What `VARNAME` can continue with.
    fn continues_variable(self) -> bool;
}
impl NameCharacter for char {
    fn starts_prefix(self) -> bool {
        matches!(self,
            'A'..='Z' | 'a'..='z'
            | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}' | '\u{F8}'..='\u{2FF}'
            | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}'
            | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}' | '\u{3001}'..='\u{D7FF}'
            | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}' | '\u{10000}'..='\u{EFFFF}')
    }
    fn starts_label(self) -> bool {
        self == '_' || self.starts_prefix()
    }
    fn continues_name(self) -> bool {
        self == '-' || self.continues_variable()
    }
    fn starts_variable(self) -> bool {
        self.starts_label() || self.is_ascii_digit()
    }
    fn continues_variable(self) -> bool {
        self.starts_variable()
            || matches!(self, '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
    }
}
