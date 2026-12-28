//! The sets of characters that XPath regular expressions have a name for.

/// `\i`: what an XML name can start with, as the content of a class.
pub(super) const NAME_START: &str = r":A-Z_a-z\x{C0}-\x{D6}\x{D8}-\x{F6}\x{F8}-\x{2FF}\x{370}-\x{37D}\x{37F}-\x{1FFF}\x{200C}-\x{200D}\x{2070}-\x{218F}\x{2C00}-\x{2FEF}\x{3001}-\x{D7FF}\x{F900}-\x{FDCF}\x{FDF0}-\x{FFFD}\x{10000}-\x{EFFFF}";
/// What `\c` has besides [`NAME_START`]: the rest of an XML name.
pub(super) const NAME_MORE: &str = r"\-.0-9\x{B7}\x{300}-\x{36F}\x{203F}-\x{2040}";
/// What `\w` leaves out. An underscore is punctuation, so it is no `\w` in XPath.
pub(super) const NO_WORD: &str = r"\p{P}\p{Z}\p{C}";
/// `\s`, which is not all whitespace of Unicode.
pub(super) const SPACE: &str = r" \t\n\r";

/// The characters of [`SPACE`].
pub(super) const SPACES: [char; 4] = [' ', '\t', '\n', '\r'];
/// A class without a character.
pub(super) const NOTHING: &str = r"[a&&b]";

/// The general categories of Unicode, for `\p`.
pub(super) const CATEGORIES: [&str; 36] = [
    "L", "Lu", "Ll", "Lt", "Lm", "Lo", "M", "Mn", "Mc", "Me", "N", "Nd", "Nl", "No", "P", "Pc",
    "Pd", "Ps", "Pe", "Pi", "Pf", "Po", "Z", "Zs", "Zl", "Zp", "S", "Sm", "Sc", "Sk", "So", "C",
    "Cc", "Cf", "Co", "Cn",
];
