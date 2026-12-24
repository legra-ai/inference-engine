//! N-Triples text of terms, the form of the dictionary.
mod syntax;
mod text;
pub(crate) use syntax::TermSyntax;
pub(crate) use text::{BlankLabels, TermText};
