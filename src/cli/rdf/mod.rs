//! RDF terms of the command: those that it states itself, and N-Triples text of the others.
mod statement;
mod syntax;
mod text;
pub(super) mod vocab;
pub(super) use statement::{Literal, NamedNode, Term};
pub(super) use syntax::TermSyntax;
pub(super) use text::{BlankLabels, TermText};
