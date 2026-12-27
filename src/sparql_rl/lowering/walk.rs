//! What a property path with `*`, `+` or `?` around it consists of.
use super::LoweringErrorReason;
use super::expressions::Lowered;
use crate::sparql_syntax::{Path, Repetition};
use datalog_structural_model::{ConstantSymbol, Term};
use iri_rfc3987::Iri;

/// One property, or a path that is repeated itself.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Hop {
    Property {
        property: Term,
        is_inverse: bool,
    },
    /// Any property but these.
    Other {
        // bounded: written out in one path.
        excluded: Vec<Term>,
        is_inverse: bool,
    },
    Repeated(Box<Walk>),
}
/// A repeated path. It leads to each node once, so only the set of its ways matters: an
/// alternative is some more ways, and `?` inside another path is a way with and one without it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Walk {
    /// Whether it leads from a node to itself without a step.
    pub has_zero: bool,
    /// Whether it can go on where one of its ways ends.
    pub has_many: bool,
    /// The ways to go once. None is empty.
    // bounded: `Walk::MOST`.
    pub ways: Vec<Vec<Hop>>,
}
impl Walk {
    /// More ways, or hops in one of them, are too many.
    const MOST: usize = 1_000;

    pub fn new(path: &Path, repetition: Repetition, is_inverse: bool) -> Lowered<Self> {
        let repeated = [repetition.has_zero(), repetition.has_many()];
        Self::of(path, repeated, is_inverse)
    }
    /// A path that is not repeated.
    pub fn once(path: &Path, is_inverse: bool) -> Lowered<Self> {
        Self::of(path, [false, false], is_inverse)
    }
    fn of(path: &Path, repeated: [bool; 2], is_inverse: bool) -> Lowered<Self> {
        let (mut path, mut is_inverse) = (path, is_inverse);
        let [mut has_zero, mut has_many] = repeated;
        // A path that is repeated twice is one with the largest of both repetitions.
        loop {
            path = match path {
                Path::Repeated(inner, repetition) => {
                    has_zero |= repetition.has_zero();
                    has_many |= repetition.has_many();
                    inner
                }
                Path::Inverse(inner) => {
                    is_inverse = !is_inverse;
                    inner
                }
                _ => break,
            };
        }
        // bounded: `Walk::MOST`.
        let mut ways: Vec<Vec<Hop>> = Vec::new();
        for way in Self::ways(path, is_inverse)? {
            if way.is_empty() {
                has_zero = true;
            } else if !ways.contains(&way) {
                ways.push(way);
            }
        }
        Ok(Self {
            has_zero,
            has_many,
            ways,
        })
    }
    /// Whether a hop is a repeated path.
    pub fn is_nested(&self) -> bool {
        let mut hops = self.ways.iter().flatten();
        hops.any(|hop| matches!(hop, Hop::Repeated(_)))
    }
    fn term(property: &Iri<String>) -> Term {
        Term::Constant(ConstantSymbol::new(property.as_str()))
    }
    const fn refuse_too_many(count: usize) -> Lowered<()> {
        if count > Self::MOST {
            return Err(LoweringErrorReason::PathTooLong { limit: Self::MOST });
        }
        Ok(())
    }
    /// The sequences of hops that a path stands for. An empty one leads to the same node.
    fn ways(path: &Path, is_inverse: bool) -> Lowered<Vec<Vec<Hop>>> {
        Ok(match path {
            Path::Predicate(property) => vec![vec![Hop::Property {
                property: Self::term(property),
                is_inverse,
            }]],
            Path::Inverse(path) => Self::ways(path, !is_inverse)?,
            Path::Negated(set) => {
                let sides = [(&set.forwards, is_inverse), (&set.backwards, !is_inverse)];
                let sides = sides.into_iter().filter_map(|(excluded, is_inverse)| {
                    let excluded = excluded.as_ref()?.iter().map(Self::term).collect();
                    Some(vec![Hop::Other {
                        excluded,
                        is_inverse,
                    }])
                });
                sides.collect()
            }
            Path::Alternative(parts) => {
                let mut all = Vec::new();
                for part in parts {
                    all.extend(Self::ways(part, is_inverse)?);
                    Self::refuse_too_many(all.len())?;
                }
                all
            }
            Path::Sequence(parts) => {
                let mut all = vec![Vec::new()];
                let mut parts: Vec<_> = parts.iter().collect();
                if is_inverse {
                    parts.reverse();
                }
                for part in parts {
                    let ways = Self::ways(part, is_inverse)?;
                    Self::refuse_too_many(all.len().saturating_mul(ways.len()))?;
                    let longer = all
                        .iter()
                        .flat_map(|way| ways.iter().map(|next| [&way[..], next].concat()));
                    all = longer.collect();
                    let longest = all.iter().map(Vec::len).max();
                    Self::refuse_too_many(longest.unwrap_or_default())?;
                }
                all
            }
            Path::Repeated(path, repetition) => {
                let walk = Self::new(path, *repetition, is_inverse)?;
                if walk.has_many {
                    vec![vec![Hop::Repeated(Box::new(walk))]]
                } else {
                    let nothing = walk.has_zero.then(Vec::new);
                    walk.ways.into_iter().chain(nothing).collect()
                }
            }
        })
    }
}
