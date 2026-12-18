use super::{ValueCatalogue, ValueResources};
use rdf_reasoning::{RdfMappedDatatypeSet, RdfSelectedValue};

/// The value a constrained resource denotes in one model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::entailment) enum Denotation {
    /// The value of a named literal in a tight finite region.
    Named(RdfSelectedValue),
    /// An unnamed value, shared by every resource choosing this token.
    Token { id: usize, region: usize },
}

struct Frame {
    // bounded: named values and tokens of the finite catalogue's regions.
    choices: Vec<Denotation>,
    next: usize,
}

/// Depth-first enumeration of value assignments to constrained resources.
///
/// Each resource chooses a new unnamed value in a region within its typing, an
/// unnamed value already chosen by an earlier resource, or a named value. A new
/// value of an ample region dominates every other choice of a region whose
/// profile contains that region's profile: mapping it onto the other choice is
/// a homomorphism of the models, so only undominated choices are enumerated.
/// Choices within tight finite regions are enumerated exhaustively, which
/// covers every equality pattern their capacity forces.
pub(in crate::entailment) struct Assignments<'a, T> {
    catalogue: &'a ValueCatalogue<T>,
    resources: &'a ValueResources<T>,
    // bounded: one frame per constrained resource.
    frames: Vec<Frame>,
    started: bool,
}
impl<'a, T: Clone + Eq> Assignments<'a, T> {
    pub fn new(catalogue: &'a ValueCatalogue<T>, resources: &'a ValueResources<T>) -> Self {
        Self {
            catalogue,
            resources,
            frames: Vec::new(),
            started: false,
        }
    }

    /// Advance to the next complete assignment; `false` when exhausted.
    pub fn advance(&mut self) -> bool {
        if self.started {
            if !self.backtrack() {
                return false;
            }
        } else {
            self.started = true;
        }
        self.fill()
    }

    /// The current denotation of each constrained resource, in resource order.
    pub fn current(&self) -> impl Iterator<Item = (&T, &Denotation)> {
        self.resources
            .constrained
            .iter()
            .zip(&self.frames)
            .map(|(resource, frame)| (&resource.term, &frame.choices[frame.next]))
    }

    fn backtrack(&mut self) -> bool {
        while let Some(top) = self.frames.last_mut() {
            top.next += 1;
            if top.next < top.choices.len() {
                return true;
            }
            self.frames.pop();
        }
        false
    }

    fn fill(&mut self) -> bool {
        while self.frames.len() < self.resources.constrained.len() {
            let choices = self.choices(self.frames.len());
            if choices.is_empty() {
                if !self.backtrack() {
                    return false;
                }
                continue;
            }
            self.frames.push(Frame { choices, next: 0 });
        }
        true
    }

    fn choices(&self, depth: usize) -> Vec<Denotation> {
        let typing = self.resources.constrained[depth].typing;
        let ample: Vec<usize> = self
            .catalogue
            .within(typing)
            .filter(|r| self.resources.regions[*r].ample)
            .collect();
        let dominated = |region: usize| {
            let profile = self.catalogue.regions[region].profile();
            ample
                .iter()
                .any(|a| *a != region && self.catalogue.regions[*a].profile().is_subset_of(profile))
        };
        let mut choices = Vec::new();
        for region in self.catalogue.within(typing) {
            if dominated(region) {
                continue;
            }
            let used = &self.resources.regions[region];
            if used.ample {
                choices.push(Denotation::Token { id: depth, region });
                continue;
            }
            choices.extend(used.named.iter().cloned().map(Denotation::Named));
            let tokens = self.tokens(depth, region);
            let taken = tokens.len() as u128 + used.named.len() as u128;
            choices.extend(tokens);
            if self.catalogue.regions[region].capacity().admits(taken + 1) {
                choices.push(Denotation::Token { id: depth, region });
            }
        }
        choices
    }

    // Distinct unnamed values chosen by resources before `depth` in `region`.
    fn tokens(&self, depth: usize, region: usize) -> Vec<Denotation> {
        self.frames[..depth]
            .iter()
            .map(|frame| &frame.choices[frame.next])
            .filter(|choice| {
                matches!(choice, Denotation::Token { id, region: r } if *r == region && *id < depth)
            })
            .fold(Vec::new(), |mut tokens, choice| {
                if !tokens.contains(choice) {
                    tokens.push(choice.clone());
                }
                tokens
            })
    }
}

impl Denotation {
    /// The datatypes typing this value.
    pub fn profile<T: Clone + Eq>(&self, catalogue: &ValueCatalogue<T>) -> RdfMappedDatatypeSet {
        match self {
            Self::Named(value) => value.profile(catalogue.map),
            Self::Token { region, .. } => catalogue.regions[*region].profile(),
        }
    }
}
