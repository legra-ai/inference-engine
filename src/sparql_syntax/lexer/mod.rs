//! From text to tokens, one at a time. The longest token wins.

mod cursor;
mod names;
mod quoted;
mod scan;

pub(super) use scan::Lexer;
