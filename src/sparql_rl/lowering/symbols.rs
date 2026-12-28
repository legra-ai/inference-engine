use super::LoweringErrorReason;
pub use crate::reasoning::BASE_TRIPLE_RELATION;
use crate::sparql_rl::MatchedGraph;
use crate::sparql_syntax::{
    BlankNode, LiteralText, PredicatePattern, TermPattern, TriplePattern, Variable,
};
use datalog_structural_model::{
    Atom, ConstantSymbol, GroundAtom, GroundTerm, PredicateSymbol, Term, ValidationLimits,
    VariableSymbol,
};
use rdf_reasoning::TRIPLE_RELATION;
use rdf_structural_model::Literal;

impl MatchedGraph {
    pub(super) fn relation(self) -> PredicateSymbol {
        PredicateSymbol::new(match self {
            Self::Everything => TRIPLE_RELATION,
            Self::Base => BASE_TRIPLE_RELATION,
        })
    }
}
impl From<&Variable> for VariableSymbol {
    fn from(variable: &Variable) -> Self {
        Self::new(variable.name())
    }
}
/// Tells the variables of solutions from one that SPARQL does not have.
pub(super) trait SolutionVariable {
    fn is_of_solution(&self) -> bool;
}
impl SolutionVariable for VariableSymbol {
    /// The predicate of a step with `!` or `|` is none (`Variable::for_step`), nor is a node
    /// between two steps with `^` around them. A blank node, and a node between two other steps, are
    /// variables for SPARQL as well (SPARQL 1.2, 18.3.2).
    fn is_of_solution(&self) -> bool {
        let name = self.as_str();
        !name.starts_with(Variable::STEP) && !name.contains(BlankNode::HIDDEN)
    }
}
/// A blank node of a body is a variable. No variable of the text has such a name.
impl From<&BlankNode> for VariableSymbol {
    fn from(node: &BlankNode) -> Self {
        Self::new(node.symbol())
    }
}
impl BlankNode {
    /// What the name of a hidden one has. No name in a text can contain it.
    pub(in crate::sparql_rl) const HIDDEN: char = '^';
    fn symbol(&self) -> String {
        match self {
            Self::Labelled(label) => format!("_:{}", label.as_str()),
            // A label cannot contain this mark, so these stay apart.
            Self::Anonymous(number) => format!("_:#{number}"),
            Self::Hidden(number) => format!("_:{}{number}", Self::HIDDEN),
        }
    }
    /// The variable for the new blank node that this one stands for in a head. The body
    /// can use the same label for something else.
    pub(super) fn made(&self) -> VariableSymbol {
        VariableSymbol::new(format!("new{}", self.symbol()))
    }
}

/// Turns the triples of patterns, templates and data into atoms.
pub(in crate::sparql_rl) struct Atoms {
    relation: PredicateSymbol,
    blank_node: fn(&BlankNode) -> Term,
}
impl Atoms {
    pub fn literal(literal: &Literal) -> Term {
        Term::Constant(ConstantSymbol::new(LiteralText(literal).to_string()))
    }
    /// For patterns, whose blank nodes are variables.
    pub fn pattern(graph: MatchedGraph) -> Self {
        Self {
            relation: graph.relation(),
            blank_node: |node| Term::Variable(node.into()),
        }
    }
    /// For heads, whose blank nodes are new each time.
    pub const fn template(relation: PredicateSymbol) -> Self {
        Self {
            relation,
            blank_node: |node| Term::Variable(node.made()),
        }
    }
    /// For data blocks, whose blank nodes are always the same.
    fn data() -> Self {
        Self {
            relation: MatchedGraph::Everything.relation(),
            blank_node: |node| Term::Constant(ConstantSymbol::new(node.symbol())),
        }
    }
    pub fn fact(triple: &TriplePattern) -> Result<GroundAtom, LoweringErrorReason> {
        let atom = Self::data().atom(triple)?;
        Self::ground(atom)
    }
    fn ground(atom: Atom) -> Result<GroundAtom, LoweringErrorReason> {
        let args = atom.terms.into_iter().map(|term| match term {
            Term::TripleTerm(atom) => {
                Self::ground(*atom).map(|atom| GroundTerm::TripleTerm(Box::new(atom)))
            }
            Term::Constant(constant) => Ok(GroundTerm::Constant(constant)),
            // Variables. The atom has no other terms.
            _ => Err(LoweringErrorReason::VariableInData),
        });
        Ok(GroundAtom {
            predicate: atom.predicate,
            args: args.collect::<Result<_, _>>()?,
        })
    }
    pub fn atom(&self, triple: &TriplePattern) -> Result<Atom, LoweringErrorReason> {
        self.nested(&self.relation, triple, 0)
    }
    fn nested(
        &self,
        relation: &PredicateSymbol,
        triple: &TriplePattern,
        depth: usize,
    ) -> Result<Atom, LoweringErrorReason> {
        let limit = ValidationLimits::STANDARD_TRIPLE_TERM_NESTING;
        if depth > limit {
            return Err(LoweringErrorReason::NestedTripleTerm { limit });
        }
        let predicate = match &triple.predicate {
            PredicatePattern::Variable(variable) => Term::Variable(variable.into()),
            PredicatePattern::Iri(iri) => Term::Constant(ConstantSymbol::new(iri.as_str())),
        };
        Ok(Atom {
            predicate: relation.clone(),
            terms: vec![
                self.term(&triple.subject, depth)?,
                predicate,
                self.term(&triple.object, depth)?,
            ],
        })
    }
    pub fn term(&self, term: &TermPattern, depth: usize) -> Result<Term, LoweringErrorReason> {
        Ok(match term {
            TermPattern::Variable(variable) => Term::Variable(variable.into()),
            TermPattern::Iri(iri) => Term::Constant(ConstantSymbol::new(iri.as_str())),
            TermPattern::Literal(literal) => Self::literal(literal),
            TermPattern::BlankNode(node) => (self.blank_node)(node),
            TermPattern::Triple(triple) => {
                // A triple term is a value and belongs to no graph.
                let relation = MatchedGraph::Everything.relation();
                Term::TripleTerm(Box::new(self.nested(&relation, triple, depth + 1)?))
            }
        })
    }
}
