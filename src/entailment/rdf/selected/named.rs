use super::SelectedReads;
use crate::{
    entailment::{
        ValueModelError,
        numeric::values::Recognition,
        values::{RegionUse, ValueCatalogue},
    },
    reasoning::{
        LiteralOccurrenceCursor, LiteralRole, LiteralTermAccess, OccurrenceLimits,
        Rdf12LiteralOccurrences, TripleSource,
    },
};
use std::num::NonZeroU64;

/// Named values of source and target literals in finite regions.
///
/// The first pass counts literal occurrences per finite region, an upper bound
/// on distinct values. Only regions where that bound leaves too few unnamed
/// values for their users are read again to retain their distinct values.
pub(in crate::entailment::rdf) struct NamedValues<'a> {
    pub reads: &'a mut SelectedReads,
    pub traversal: OccurrenceLimits,
    pub occurrences: NonZeroU64,
}
impl NamedValues<'_> {
    pub async fn record<S, G, A>(
        &mut self,
        source: &S,
        target: &G,
        access: &A,
        catalogue: &ValueCatalogue<S::Term>,
        regions: &mut [RegionUse],
    ) -> Result<(), ValueModelError<S::Error>>
    where
        S: TripleSource,
        G: TripleSource<Term = S::Term, Error = S::Error>,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
    {
        let limit = self.reads.map().models.named() as usize;
        for pass in [Pass::Count, Pass::Collect] {
            // bounded: one flag per catalogue region.
            let tight: Vec<bool> = catalogue
                .regions
                .iter()
                .zip(regions.iter())
                .map(|(region, used)| {
                    pass == Pass::Collect
                        && !region
                            .capacity()
                            .admits(u128::from(used.users) + u128::from(used.occurrences))
                })
                .collect();
            if pass == Pass::Collect && !tight.contains(&true) {
                return Ok(());
            }
            self.scan(
                source,
                LiteralRole::Source,
                access,
                catalogue,
                regions,
                &tight,
                pass,
                limit,
            )
            .await?;
            self.scan(
                target,
                LiteralRole::TargetContext,
                access,
                catalogue,
                regions,
                &tight,
                pass,
                limit,
            )
            .await?;
        }
        for used in regions.iter_mut().filter(|used| !used.named.is_empty()) {
            used.occurrences = used.named.len() as u64;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn scan<G, A>(
        &mut self,
        graph: &G,
        role: LiteralRole,
        access: &A,
        catalogue: &ValueCatalogue<G::Term>,
        regions: &mut [RegionUse],
        tight: &[bool],
        pass: Pass,
        limit: usize,
    ) -> Result<(), ValueModelError<G::Error>>
    where
        G: TripleSource,
        A: LiteralTermAccess<Term = G::Term, Error = G::Error>,
    {
        let roots = graph
            .scan([None, None, None])
            .await
            .map_err(ValueModelError::Storage)?;
        let mut cursor = Rdf12LiteralOccurrences::new(roots, access, role, self.traversal);
        let mut seen = 0_u64;
        while let Some((_, mut reader)) = cursor.next().await.map_err(ValueModelError::from)? {
            if seen == self.occurrences.get() {
                return Err(ValueModelError::NamedValueLimit);
            }
            seen += 1;
            crate::cooperative::checkpoint(seen).await;
            let Some(value) = self
                .reads
                .value(&mut reader, Recognition::Comparable)
                .await
                .map_err(ValueModelError::Value)?
            else {
                continue;
            };
            let Some(region) = catalogue.region_of(value.profile(catalogue.map)) else {
                continue;
            };
            if !catalogue.is_finite(region) {
                continue;
            }
            let used = &mut regions[region];
            match pass {
                Pass::Count => used.occurrences += 1,
                Pass::Collect if tight[region] && !used.named.contains(&value) => {
                    if used.named.len() == limit {
                        return Err(ValueModelError::NamedValueLimit);
                    }
                    used.named.push(value);
                }
                Pass::Collect => {}
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Pass {
    Count,
    Collect,
}
