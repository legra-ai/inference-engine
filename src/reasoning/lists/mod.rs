//! Rules whose premises depend on a list in the data.
//!
//! The shared catalogue has such a rule for lists of one length. The executor reads the
//! lists that a rule is about ([`reader`]), and makes ordinary rules of them
//! ([`instance`]). It does so again when a round added something to a list ([`state`]).
mod instance;
mod kept;
mod reader;
mod state;
use instance::{Axiom, Instances};
use kept::Kept;
pub use reader::MalformedList;
use reader::Reader;
pub(super) use state::{ListRules, Lists};
