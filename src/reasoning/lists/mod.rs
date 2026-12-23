//! Rules whose premises depend on a list in the data.
//!
//! The shared catalogue has such a rule for lists of one length. The executor reads the
//! lists that a rule is about ([`reader`]), and makes ordinary rules of them
//! ([`instance`]). It does so again when a round added something to a list ([`state`]).
mod instance;
mod kept;
mod reader;
mod rules;
mod state;
use instance::{Axiom, Instances};
pub(super) use kept::Kept;
pub use reader::MalformedList;
pub(super) use reader::SAME_AS;
pub(crate) use reader::{ListNames, ListReader, ListedMembers};
pub(super) use rules::ListRules;
pub(super) use state::Lists;
