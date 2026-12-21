use super::{ValueCatalogue, ValueResources};
use rdf_reasoning::{RdfMappedDatatypeSet, RdfSelectedValue};
use std::borrow::Borrow;

/// The value a constrained resource denotes in one model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::entailment) enum Denotation {
    /// The value of a named literal in a tight finite region.
    Named(RdfSelectedValue),
    /// An unnamed value, shared by every resource choosing this token. The
    /// first `ValueResources::fixed` ids are the enclosing case's values; the
    /// others number the constrained resources that chose a new value.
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
pub(in crate::entailment) struct Assignments<'a, T, R> {
    catalogue: &'a ValueCatalogue<T>,
    resources: R,
    // bounded: one frame per constrained resource.
    frames: Vec<Frame>,
    started: bool,
}
impl<'a, T: Clone + Eq, R: Borrow<ValueResources<T>>> Assignments<'a, T, R> {
    pub fn new(catalogue: &'a ValueCatalogue<T>, resources: R) -> Self {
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
            .borrow()
            .constrained
            .iter()
            .zip(&self.frames)
            .map(|(resource, frame)| (&resource.term, &frame.choices[frame.next]))
    }

    /// Whether every resource can take a distinct value of the region, so that
    /// choosing it only adds its datatype typings.
    pub fn is_ample(&self, region: usize) -> bool {
        self.resources.borrow().regions[region].ample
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
        while self.frames.len() < self.resources.borrow().constrained.len() {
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
        let resources = self.resources.borrow();
        let id = resources.fixed.len() + depth;
        let typing = resources.constrained[depth].typing;
        let mut choices = Vec::new();
        for region in resources.undominated(self.catalogue, typing) {
            let used = &resources.regions[region];
            if used.ample {
                choices.push(Denotation::Token { id, region });
                continue;
            }
            choices.extend(used.named.iter().cloned().map(Denotation::Named));
            let tokens = self.tokens(depth, region);
            let taken = tokens.len() as u128 + used.named.len() as u128;
            choices.extend(tokens);
            if self.catalogue.regions[region].capacity().admits(taken + 1) {
                choices.push(Denotation::Token { id, region });
            }
        }
        choices
    }

    // Distinct unnamed values of `region` fixed by the enclosing case or chosen
    // by resources before `depth`.
    fn tokens(&self, depth: usize, region: usize) -> Vec<Denotation> {
        let fixed = &self.resources.borrow().fixed;
        let mut tokens: Vec<Denotation> = fixed
            .iter()
            .enumerate()
            .filter(|(_, value)| value.region == region)
            .map(|(id, _)| Denotation::Token { id, region })
            .collect();
        for frame in &self.frames[..depth] {
            let choice = &frame.choices[frame.next];
            if matches!(choice, Denotation::Token { region: r, .. } if *r == region)
                && !tokens.contains(choice)
            {
                tokens.push(choice.clone());
            }
        }
        tokens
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
