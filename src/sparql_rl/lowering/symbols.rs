use super::LoweringErrorReason;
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

/// The relation of the triples in the base graph, without data blocks and conclusions.
pub const BASE_TRIPLE_RELATION: &str = "urn:inference-engine:sparql-rl:base-triple";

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
/// A blank node of a body is a variable. No variable of the text has such a name.
impl From<&BlankNode> for VariableSymbol {
    fn from(node: &BlankNode) -> Self {
        Self::new(node.symbol())
    }
}
impl BlankNode {
    fn symbol(&self) -> String {
        match self {
            Self::Labelled(label) => format!("_:{}", label.as_str()),
            // A label cannot contain this mark, so these stay apart.
            Self::Anonymous(number) => format!("_:#{number}"),
        }
    }
    /// The variable for the new blank node that this one stands for in a head. The body
    /// can use the same label for something else.
    pub(super) fn made(&self) -> VariableSymbol {
        VariableSymbol::new(format!("new{}", self.symbol()))
    }
}

/// Turns the triples of patterns, templates and data into atoms.
pub(super) struct Atoms {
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
    pub fn template() -> Self {
        Self {
            relation: MatchedGraph::Everything.relation(),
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
            Term::Variable(_) | Term::Skolem { .. } => Err(LoweringErrorReason::VariableInData),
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
    fn term(&self, term: &TermPattern, depth: usize) -> Result<Term, LoweringErrorReason> {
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
