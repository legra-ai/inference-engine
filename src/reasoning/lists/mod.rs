//! Rules whose premises depend on a list in the data.
//!
//! The shared catalogue has such a rule for lists of one length. The executor reads the
//! lists that a rule is about ([`reader`]), and makes ordinary rules of them
//! ([`instance`]). It does so again when a round added something to a list ([`state`]).
//! A store that can evaluate many lists together gets the lists instead ([`bulk`]).
mod bulk;
mod instance;
mod kept;
mod reader;
mod rules;
mod state;
pub use bulk::ListRound;
use instance::{Axiom, Instances};
pub(crate) use kept::Kept;
#[cfg(feature = "engine")]
pub(crate) use kept::KeptList;
pub use reader::MalformedList;
pub(super) use reader::SAME_AS;
pub(crate) use reader::{ListNames, ListReader, ListedMembers};
pub(super) use rules::ListRules;
pub(super) use state::Lists;
