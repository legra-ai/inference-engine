//! Where the ends of a path stand in the triples that it is made of.
use crate::sparql_syntax::{Path, PredicatePattern};
use iri_rfc3987::Iri;

/// A triple at the end of a path.
pub(super) struct OuterStep<'a> {
    /// Its predicate. `None` for any but those of `except`.
    pub property: Option<&'a Iri<String>>,
    except: &'a [Iri<String>],
    end: End,
}
/// Where the end of the path is in the triple.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum End {
    Subject,
    Object,
}
impl End {
    const fn other(self) -> Self {
        match self {
            Self::Subject => Self::Object,
            Self::Object => Self::Subject,
        }
    }
}
impl OuterStep<'_> {
    /// Whether it takes each triple with its property.
    pub const fn takes_all(&self) -> bool {
        self.except.is_empty()
    }
    pub fn takes(&self, predicate: &PredicatePattern) -> bool {
        match predicate {
            PredicatePattern::Iri(iri) => !self.except.contains(iri),
            PredicatePattern::Variable(_) => true,
        }
    }
    /// The place in the triple, counted from its subject.
    pub const fn offset(&self) -> usize {
        match self.end {
            End::Subject => 0,
            End::Object => 2,
        }
    }
}
impl Path {
    /// The triples that a way along this path can start and end with.
    // bounded: written out in one query.
    pub(super) fn outer_steps(&self) -> [Vec<OuterStep<'_>>; 2] {
        [End::Subject, End::Object].map(|end| {
            let mut found = Vec::new();
            self.steps_at(end, &mut found);
            found
        })
    }
    fn steps_at<'a>(&'a self, end: End, found: &mut Vec<OuterStep<'a>>) {
        match self {
            Self::Predicate(iri) => found.push(OuterStep {
                property: Some(iri),
                except: &[],
                end,
            }),
            Self::Inverse(path) => path.steps_at(end.other(), found),
            Self::Repeated(path, _) => path.steps_at(end, found),
            Self::Alternative(parts) => {
                for part in parts {
                    part.steps_at(end, found);
                }
            }
            Self::Sequence(parts) => {
                let mut parts = parts.iter();
                while let Some(part) = match end {
                    End::Subject => parts.next(),
                    End::Object => parts.next_back(),
                } {
                    part.steps_at(end, found);
                    if !part.can_be_empty() {
                        break;
                    }
                }
            }
            Self::Negated(set) => {
                let both = [(&set.forwards, end), (&set.backwards, end.other())];
                for (except, end) in both {
                    found.extend(except.as_ref().map(|except| OuterStep {
                        property: None,
                        except,
                        end,
                    }));
                }
            }
        }
    }
}
