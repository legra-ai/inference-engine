//! The base IRI that relative IRIs of a Turtle or TriG input resolve against.
mod document;
mod option;
mod root;
pub(super) use document::DocumentBase;
pub(super) use option::BaseIri;
pub(super) use root::InputRoot;
