//! The complete engine: the store that spills to disk, and the findings (ADR 0024).
//!
//! It knows no command line, no file format and no metadata of a run. A caller says with
//! [`Settings`] what the run needs, and takes the facts with a [`Delivery`].
pub(crate) mod choice;
pub(crate) mod combined;
pub(crate) mod datatypes;
pub(crate) mod delivery;
pub(crate) mod finding;
pub(crate) mod findings;
pub(crate) mod id;
pub(crate) mod named_term;
pub(crate) mod rdf;
mod settings;
mod short;
pub(crate) mod source;
pub(crate) mod spelled;
pub(crate) mod store;
pub(crate) mod unused;
pub(crate) mod work;
pub(crate) use delivery::Delivery;
pub(crate) use settings::Settings;
pub(crate) use short::Short;
