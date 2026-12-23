//! From portable Datalog to rules over numbered variables and constants.
use super::{Atom, Creation, ProgramError, Relation, Rule, RuleReference, Slot};
use crate::reasoning::{ExecutionProfile, RuleSelection};
use datalog_structural_model::{
    self as datalog, ConstantSymbol, DatalogFeature, Literal, Program, RuleIndex, Term,
    VariableSymbol,
};
use rdf_reasoning::{OwlCardinalityRuleId, OwlContradictionRuleId, OwlListRuleId, RuleId};
use std::{collections::HashMap, num::NonZeroUsize};

/// A checked rule program that this engine can execute.
///
/// Every premise and conclusion is a triple of the graph, that is the relation
/// `rdf_reasoning::TRIPLE_RELATION`. Any number of premises and
/// variables is possible, and constants in every position. Constants are IRIs. Rules
/// can depend on their own conclusions. A rule without premises is a fact.
///
/// ```
/// use datalog_structural_model::Program;
/// use inference_engine::reasoning::RuleProgram;
/// use rdf_reasoning::RuleId;
///
/// let program = Program::try_new(vec![RuleId::ScmSvf1.definition()])?;
/// assert_eq!(RuleProgram::try_new(&program)?.rules(), 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct RuleProgram {
    /// The constants, which the rules refer to by position.
    // bounded: the constants of one finite program.
    pub(super) constants: Vec<ConstantSymbol>,
    /// Rules without premises.
    // bounded: as the shared model limits the rules of a program.
    pub(super) facts: Vec<Rule<usize>>,
    /// The other rules. Each stratum is complete before the next one starts.
    // bounded: as the shared model limits the rules of a program.
    pub(super) strata: Vec<Vec<Rule<usize>>>,
}

impl RuleProgram {
    /// Compile a Datalog program over the triples of a graph.
    ///
    /// # Errors
    /// An invalid program, a language feature that the engine does not have, or a
    /// relation other than the triples of the graph. Nothing is ever left out.
    pub fn try_new(program: &Program) -> Result<Self, ProgramError> {
        Self::compile(program, RuleReference::Program, &Signature::GRAPH)
    }
    /// Compile some definitions of the shared catalogue over other relations.
    pub(in crate::reasoning) fn native(
        rules: Vec<datalog::Rule>,
        signature: &Signature<'_>,
    ) -> Result<Self, ProgramError> {
        Self::compile(&Program { rules }, RuleReference::Program, signature)
    }
    /// One inconsistency rule of the shared catalogue.
    pub(in crate::reasoning) fn contradiction(rule: OwlContradictionRuleId) -> Self {
        let program = Program {
            rules: vec![rule.definition()],
        };
        let signature = Signature {
            premises: &[Relation::Triple, Relation::ZeroCardinality],
            head: Head::Violation(rule.witness_relation()),
        };
        Self::compile(&program, |_| RuleReference::Contradiction(rule), &signature)
            .expect("every inconsistency rule has only supported premises")
    }
    /// One rule of the shared catalogue for a maximum cardinality of 1.
    pub(in crate::reasoning) fn single(rule: OwlCardinalityRuleId) -> Self {
        let program = Program {
            rules: vec![rule.definition()],
        };
        let signature = Signature {
            premises: &[Relation::Triple, Relation::OneCardinality],
            head: Head::Triple,
        };
        Self::compile(&program, |_| RuleReference::Cardinality(rule), &signature)
            .expect("every rule about one value has only supported premises")
    }
    /// The first rule of a list clause for lists of one length.
    pub(in crate::reasoning) fn list(clause: OwlListRuleId, length: NonZeroUsize) -> Self {
        let rules = clause.rules(length);
        let mut rules = rules.expect("a caller asks for short lists only");
        let program = Program {
            rules: rules.next().into_iter().collect(),
        };
        Self::compile(&program, |_| RuleReference::List(clause), &Signature::GRAPH)
            .expect("every list clause has only supported premises")
    }
    /// How many rules there are, facts included.
    #[must_use]
    pub fn rules(&self) -> usize {
        self.facts.len() + self.strata.iter().map(Vec::len).sum::<usize>()
    }
    /// How many groups of rules are completed one after the other. Without negation
    /// or aggregation all rules are in one.
    #[must_use]
    pub fn strata(&self) -> usize {
        self.strata.len()
    }

    fn compile(
        program: &Program,
        name: impl Fn(RuleIndex) -> RuleReference,
        signature: &Signature<'_>,
    ) -> Result<Self, ProgramError> {
        program.validate().map_err(ProgramError::Invalid)?;
        let order = program.stratify().map_err(ProgramError::Invalid)?;
        let mut constants = Constants::default();
        let mut facts = Vec::new();
        let mut strata = vec![Vec::new(); order.strata.len()];
        for (index, rule) in program.rules.iter().enumerate() {
            let id = RuleIndex::new(index);
            let compiler = Compiler {
                rule: id,
                signature,
                constants: &mut constants,
                variables: Vec::new(),
            };
            let rule = compiler.rule(name(id), rule)?;
            if rule.premises.is_empty() {
                facts.push(rule);
            } else {
                strata[order.rule_stratum[index]].push(rule);
            }
        }
        strata.retain(|rules| !rules.is_empty());
        Ok(Self {
            constants: constants.names,
            facts,
            strata,
        })
    }
}
impl From<&RuleSelection> for RuleProgram {
    fn from(selection: &RuleSelection) -> Self {
        Self::of(selection.rules())
    }
}
impl RuleProgram {
    /// A program of rules of the flat catalogue.
    pub(in crate::reasoning) fn of(rules: impl Iterator<Item = RuleId>) -> Self {
        // bounded: at most the rules of the flat catalogue.
        let rules: Vec<_> = rules.collect();
        let definitions = rules.iter().map(|rule| rule.definition()).collect();
        let program = Program { rules: definitions };
        Self::compile(
            &program,
            |index| rules[index.get()].into(),
            &Signature::GRAPH,
        )
        .expect("every rule block has only supported rules")
    }
}
impl From<ExecutionProfile> for RuleProgram {
    fn from(profile: ExecutionProfile) -> Self {
        let rules = profile.rules();
        let definitions = rules.iter().map(|rule| rule.definition()).collect();
        let program = Program { rules: definitions };
        Self::compile(
            &program,
            |index| rules[index.get()].into(),
            &Signature::GRAPH,
        )
        .expect("every executable profile has only supported rules")
    }
}

/// The relations that some rules may read, and the one that they conclude.
pub(in crate::reasoning) struct Signature<'a> {
    premises: &'a [Relation],
    head: Head<'a>,
}
enum Head<'a> {
    Triple,
    /// A triple, of which a term can be a new triple term.
    TripleOfNewTerms,
    /// Not a fact but a report, by name.
    Diagnostic(&'a str),
    /// Facts that contradict each other, by name.
    Violation(&'a str),
}
impl<'a> Signature<'a> {
    pub const GRAPH: Signature<'static> = Signature {
        premises: &[Relation::Triple],
        head: Head::Triple,
    };
    pub const LITERALS: Signature<'static> = Signature {
        premises: &[Relation::LiteralDatatype],
        head: Head::Triple,
    };
    pub const OCCURRENCES: Signature<'static> = Signature {
        premises: &[Relation::AppearingTerm, Relation::AppearingTriple],
        head: Head::Triple,
    };
    pub const PROPOSITIONS: Signature<'static> = Signature {
        premises: &[Relation::Triple],
        head: Head::TripleOfNewTerms,
    };
    pub const fn diagnostic(relation: &'a str) -> Self {
        Self {
            premises: &[Relation::Triple],
            head: Head::Diagnostic(relation),
        }
    }
    fn premise(&self, name: &str) -> Option<Relation> {
        Relation::named(name).filter(|relation| self.premises.contains(relation))
    }
    fn conclusion(&self, name: &str) -> Option<Relation> {
        match self.head {
            Head::Diagnostic(relation) => (relation == name).then_some(Relation::Diagnostic),
            Head::Violation(relation) => (relation == name).then_some(Relation::Violation),
            _ => Relation::named(name).filter(|relation| *relation == Relation::Triple),
        }
    }
}

/// The distinct constants of a program.
#[derive(Default)]
struct Constants {
    // bounded: the constants of one finite program.
    names: Vec<ConstantSymbol>,
    // bounded: as `names`.
    positions: HashMap<ConstantSymbol, usize>,
}
impl Constants {
    fn position(&mut self, name: &ConstantSymbol) -> usize {
        if let Some(position) = self.positions.get(name) {
            return *position;
        }
        let position = self.names.len();
        self.names.push(name.clone());
        self.positions.insert(name.clone(), position);
        position
    }
}

/// Numbers the variables and constants of one rule.
struct Compiler<'a> {
    rule: RuleIndex,
    signature: &'a Signature<'a>,
    constants: &'a mut Constants,
    /// A variable without a name stands for a created term.
    // bounded: the variables of one finite rule.
    variables: Vec<Option<VariableSymbol>>,
}
impl Compiler<'_> {
    fn unsupported(&self, feature: DatalogFeature) -> ProgramError {
        ProgramError::Unsupported {
            rule: self.rule,
            feature,
        }
    }
    fn rule(
        mut self,
        id: RuleReference,
        rule: &datalog::Rule,
    ) -> Result<Rule<usize>, ProgramError> {
        let premises = rule.body.iter().map(|literal| self.premise(literal));
        let premises = premises.collect::<Result<_, _>>()?;
        if let Some(feature) = rule.head_form().required_feature() {
            return Err(self.unsupported(feature));
        }
        let mut atoms = rule.head.atoms();
        let (_, head) = atoms.next().expect("an atomic head has one atom");
        let mut creations = Vec::new();
        let head = self.head(head, &mut creations)?;
        Ok(Rule {
            id,
            given: Vec::new(),
            head,
            premises,
            creations,
            variables: self.variables.len(),
        })
    }
    /// Every kind of literal has its place here, supported or not.
    fn premise(&mut self, literal: &Literal) -> Result<Atom<usize>, ProgramError> {
        let feature = match literal {
            Literal::Positive(atom) => {
                let relation = self.signature.premise(atom.predicate.as_str());
                let relation = self.checked(relation, atom)?;
                let slots = atom.terms.iter().map(|term| self.slot(term));
                let slots = slots.collect::<Result<_, _>>()?;
                return Ok(Atom { relation, slots });
            }
            Literal::Negative(_) => DatalogFeature::StratifiedNegation,
            Literal::Filter(filter) => DatalogFeature::Filter(filter.kind()),
            Literal::Bind { expr, .. } => DatalogFeature::Binding(expr.kind()),
            Literal::Aggregate(_) => DatalogFeature::AggregateGroups,
        };
        Err(self.unsupported(feature))
    }
    fn head(
        &mut self,
        atom: &datalog::Atom,
        creations: &mut Vec<Creation<usize>>,
    ) -> Result<Atom<usize>, ProgramError> {
        let relation = self.signature.conclusion(atom.predicate.as_str());
        let relation = self.checked(relation, atom)?;
        let creates = matches!(self.signature.head, Head::TripleOfNewTerms);
        let mut slots = Vec::with_capacity(atom.terms.len());
        for term in &atom.terms {
            slots.push(match term {
                Term::TripleTerm(quoted) if creates => {
                    // A nested term is made before the one that contains it.
                    let triple = self.head(quoted, creations)?;
                    let variable = self.variables.len();
                    self.variables.push(None);
                    creations.push(Creation { variable, triple });
                    Slot::Variable(variable)
                }
                term => self.slot(term)?,
            });
        }
        Ok(Atom { relation, slots })
    }
    fn checked(
        &self,
        relation: Option<Relation>,
        atom: &datalog::Atom,
    ) -> Result<Relation, ProgramError> {
        relation
            .filter(|relation| relation.has_arity(atom.arity()))
            .ok_or_else(|| ProgramError::UnknownRelation {
                rule: self.rule,
                relation: atom.predicate.clone(),
                arity: atom.arity(),
            })
    }
    fn slot(&mut self, term: &Term) -> Result<Slot<usize>, ProgramError> {
        match term {
            Term::Constant(constant) => Ok(Slot::Constant(self.constants.position(constant))),
            Term::Variable(variable) => Ok(Slot::Variable(self.variable(variable))),
            Term::TripleTerm(_) => Err(self.unsupported(DatalogFeature::TripleTerms)),
            Term::Skolem { .. } => Err(self.unsupported(DatalogFeature::SkolemGeneration)),
        }
    }
    fn variable(&mut self, name: &VariableSymbol) -> usize {
        let mut known = self.variables.iter();
        let known = known.position(|known| known.as_ref() == Some(name));
        known.unwrap_or_else(|| {
            self.variables.push(Some(name.clone()));
            self.variables.len() - 1
        })
    }
}
