use crate::reasoning::BASE_TRIPLE_RELATION;
use datalog_structural_model::{Atom, BuiltinFilter, Literal, Term, VariableSymbol};
use rdf_reasoning::TRIPLE_RELATION;
use std::collections::HashSet;

/// The body of a Datalog rule while it is made.
#[derive(Clone, Default)]
pub(super) struct Conjunction {
    // bounded: some literals per element of one rule body.
    pub literals: Vec<Literal>,
    /// Variables of the rule that have a value, in the order in which they get it.
    // bounded: variables that one rule names.
    variables: Vec<VariableSymbol>,
    known: HashSet<VariableSymbol>,
    /// Those whose value was calculated. No atom can bind these again.
    calculated: HashSet<VariableSymbol>,
    /// An atom with all variables that has a fact for each solution.
    pub solutions: Option<Atom>,
    /// Those that are certainly nodes of the graph.
    pub nodes: HashSet<VariableSymbol>,
    /// The body around this one, if it is that of a `NOT` or `GROUP` with a path.
    pub outside: Option<Box<Outside>>,
}
/// What a path in a `NOT` or `GROUP` can start from.
#[derive(Clone)]
pub(super) struct Outside {
    pub body: Conjunction,
    /// The variables that the inside shares with it. `None` for all of them, which then stand
    /// for their values.
    // bounded: variables that one rule names.
    pub keys: Option<Vec<VariableSymbol>>,
}
impl Conjunction {
    pub fn is_calculated(&self, variable: &VariableSymbol) -> bool {
        self.calculated.contains(variable)
    }
    pub fn is_bound(&self, variable: &VariableSymbol) -> bool {
        self.known.contains(variable)
    }
    pub fn variables(&self) -> &[VariableSymbol] {
        &self.variables
    }
    pub fn bind(&mut self, variable: VariableSymbol) {
        if self.known.insert(variable.clone()) {
            self.variables.push(variable);
            self.solutions = None;
        }
    }
    pub fn bind_calculated(&mut self, variable: VariableSymbol) {
        self.calculated.insert(variable.clone());
        self.bind(variable);
    }
    /// Start again with one atom that has all solutions so far.
    pub fn restart(&mut self, solutions: Atom) {
        self.literals = vec![Literal::Positive(solutions.clone())];
        self.calculated.clear();
        self.solutions = Some(solutions);
    }
    /// Add an atom that has to match. A variable whose value was calculated gets another
    /// name in it and has to be the same term.
    pub fn matches(&mut self, mut atom: Atom, mut fresh: impl FnMut() -> VariableSymbol) {
        // bounded: variables of one atom.
        let mut renamed = Vec::new();
        Self::rename(&mut atom, &mut |variable| {
            if !self.calculated.contains(variable) {
                return;
            }
            let other = fresh();
            renamed.push((other.clone(), variable.clone()));
            *variable = other;
        });
        atom.visit_variables(&mut |variable| {
            if !renamed.iter().any(|(other, _)| other == variable) {
                self.bind(variable.clone());
            }
        });
        if [TRIPLE_RELATION, BASE_TRIPLE_RELATION].contains(&atom.predicate.as_str()) {
            for term in [&atom.terms[0], &atom.terms[2]] {
                if let Term::Variable(variable) = term {
                    self.nodes.insert(variable.clone());
                }
            }
        }
        self.literals.push(Literal::Positive(atom));
        for (left, right) in renamed {
            let same = BuiltinFilter::SameTerm(Term::Variable(left), Term::Variable(right));
            self.literals.push(Literal::Filter(same));
        }
    }
    fn rename(atom: &mut Atom, rename: &mut impl FnMut(&mut VariableSymbol)) {
        for term in &mut atom.terms {
            match term {
                Term::Variable(variable) => rename(variable),
                // At most as deep as the model allows triple terms to be.
                Term::TripleTerm(inner) => Self::rename(inner, rename),
                Term::Constant(_) | Term::Skolem { .. } => {}
            }
        }
    }
}
