//! The Git origin of an input file in a work tree.
mod blob;
mod forge;
mod origin;
mod remote;
pub(super) use blob::{GitBlobHasher, GitBlobId};
pub(super) use origin::GitOrigin;
