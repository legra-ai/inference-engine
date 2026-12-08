//! Test-owned disk providers; no production storage adapter or scalability claim.
mod disk;
mod fixture;
mod scratch;
mod snapshot;
use disk::{Db, Left, Right, blocking};
use inference_engine::graph_analysis::isomorphism::{
    IdentityModel, IsomorphismFinder, IsomorphismLimits,
};
pub use scratch::Scratch;
pub use snapshot::{Bridge, Fault, IdentityError, Snapshot};
use std::{
    io,
    num::{NonZeroU32, NonZeroU64},
    path::PathBuf,
};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Case {
    Nested,
    EmptyDefault,
    LastPermutation,
    Larger,
    SharedMismatch,
    MissingEmpty,
    LiteralEqual,
    LiteralLexicalMismatch,
    LiteralLanguageMismatch,
    LiteralDirectionMismatch,
}
pub struct Harness {
    pub left: Snapshot<Left>,
    pub right: Snapshot<Right>,
    pub bridge: Bridge,
    pub scratch: Scratch,
    root: PathBuf,
}
impl Harness {
    pub async fn open(case: Case, fault: Fault) -> io::Result<Self> {
        let root = blocking(|| Ok(tempfile::tempdir()?.keep())).await?;
        let l = root.join("source.redb");
        let r = root.join("target.redb");
        fixture::create(l.clone(), case, false).await?;
        fixture::create(r.clone(), case, true).await?;
        let left = Snapshot::new(Db::open(l).await?, Fault::None);
        let right = Snapshot::new(Db::open(r).await?, fault);
        let bridge = Bridge {
            left: left.db.clone(),
            right: right.db.clone(),
        };
        let scratch = Scratch::create(root.join("scratch.redb")).await?;
        Ok(Self {
            left,
            right,
            bridge,
            scratch,
            root,
        })
    }
    pub async fn close(self) -> io::Result<()> {
        let root = self.root.clone();
        // Audited async native boundary: all final database handles close here.
        blocking(move || {
            drop(self);
            Ok(())
        })
        .await?;
        tokio::fs::remove_dir_all(root).await
    }
}
pub fn byte_limited_finder() -> IsomorphismFinder {
    IsomorphismFinder::new(
        IdentityModel::Rdf12,
        IsomorphismLimits::new(
            NonZeroU64::new(2_000_000).unwrap(),
            NonZeroU64::new(1).unwrap(),
            NonZeroU32::new(8).unwrap(),
        ),
    )
}
pub fn finder() -> IsomorphismFinder {
    IsomorphismFinder::new(
        IdentityModel::Rdf12,
        IsomorphismLimits::new(
            NonZeroU64::new(2_000_000).unwrap(),
            NonZeroU64::new(10_000_000).unwrap(),
            NonZeroU32::new(8).unwrap(),
        ),
    )
}
