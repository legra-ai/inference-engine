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
/// Some hops one after the other.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Way {
    /// None leads to the same node.
    // bounded: `Walk::MOST`.
    pub hops: Vec<Hop>,
    /// Whether it only starts at nodes of the graph, whatever the query names. A path has a
    /// variable between two steps, so that is so for each sequence, even if it has no hops.
    pub needs_node: bool,
}
impl From<Hop> for Way {
    fn from(hop: Hop) -> Self {
        Self {
            hops: vec![hop],
            needs_node: false,
        }
    }
}
impl Way {
    /// This one, and then another one.
    fn then(&self, next: &Self) -> Self {
        Self {
            hops: [&self.hops[..], &next.hops].concat(),
            needs_node: self.needs_node || next.needs_node,
        }
    }
    /// Whether a term that is no node leads to itself, if the query names it.
    fn stays(&self) -> bool {
        let stays = self.hops.iter().all(|hop| match hop {
            Hop::Property { .. } | Hop::Other { .. } => false,
            Hop::Repeated(walk) => walk.stays(),
        });
        stays && !self.needs_node
    }
}
/// A repeated path. It leads to each node once, so only the set of its ways matters: an
/// alternative is some more ways, and `?` inside another path is a way with and one without it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Walk {
    /// Whether it leads from a node to itself without a step.
    pub has_zero: bool,
    /// Whether it does so from a term that is no node, if the query names it.
    names_itself: bool,
    /// Whether it can go on where one of its ways ends.
    pub has_many: bool,
    /// The ways to go once. None is empty.
    // bounded: `Walk::MOST`.
    pub ways: Vec<Way>,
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
        let mut names_itself = has_zero;
        // bounded: `Walk::MOST`.
        let mut ways: Vec<Way> = Vec::new();
        for way in Self::ways(path, is_inverse)? {
            if way.hops.is_empty() {
                has_zero = true;
                names_itself |= way.stays();
            } else if !ways.contains(&way) {
                ways.push(way);
            }
        }
        Ok(Self {
            has_zero,
            names_itself,
            has_many,
            ways,
        })
    }
    /// Whether a term that is no node leads to itself, if the query names it (SPARQL 1.2, 18.5).
    pub fn stays(&self) -> bool {
        self.names_itself || self.ways.iter().any(Way::stays)
    }
    /// Whether a hop is a repeated path.
    pub fn is_nested(&self) -> bool {
        let mut hops = self.ways.iter().flat_map(|way| &way.hops);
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
    fn ways(path: &Path, is_inverse: bool) -> Lowered<Vec<Way>> {
        Ok(match path {
            Path::Predicate(property) => vec![Way::from(Hop::Property {
                property: Self::term(property),
                is_inverse,
            })],
            Path::Inverse(path) => Self::ways(path, !is_inverse)?,
            Path::Negated(set) => {
                let sides = [(&set.forwards, is_inverse), (&set.backwards, !is_inverse)];
                let sides = sides.into_iter().filter_map(|(excluded, is_inverse)| {
                    let excluded = excluded.as_ref()?.iter().map(Self::term).collect();
                    Some(Way::from(Hop::Other {
                        excluded,
                        is_inverse,
                    }))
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
                let needs_node = parts.len() > 1;
                let mut all = vec![Way {
                    needs_node,
                    ..Way::default()
                }];
                let mut parts: Vec<_> = parts.iter().collect();
                if is_inverse {
                    parts.reverse();
                }
                for part in parts {
                    let ways = Self::ways(part, is_inverse)?;
                    Self::refuse_too_many(all.len().saturating_mul(ways.len()))?;
                    let longer = all
                        .iter()
                        .flat_map(|way| ways.iter().map(|next| way.then(next)));
                    all = longer.collect();
                    let longest = all.iter().map(|way| way.hops.len()).max();
                    Self::refuse_too_many(longest.unwrap_or_default())?;
                }
                all
            }
            Path::Repeated(path, repetition) => {
                let walk = Self::new(path, *repetition, is_inverse)?;
                if walk.has_many {
                    vec![Way::from(Hop::Repeated(Box::new(walk)))]
                } else {
                    let nothing = walk.has_zero.then(|| Way {
                        needs_node: !walk.names_itself,
                        ..Way::default()
                    });
                    walk.ways.into_iter().chain(nothing).collect()
                }
            }
        })
    }
}
