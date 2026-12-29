//! From one rule of portable Datalog to rules over numbered variables and constants.
use super::{
    Atom, Calculation, Creation, Focus, Negation, OwnRelations, ProgramError, Relation, Rule,
    RuleConstant, RulePart, RuleReference, Slot,
    signature::{Head, Signature},
    unfolded::Unfolded,
};
use crate::expressions::{Expression, Function, Places, Translator, UnsupportedExpression};
use datalog_structural_model::{
    self as datalog, ConstantSymbol, DatalogFeature, GroundAtom, Literal, RuleIndex, Term,
    VariableSymbol,
};
use std::collections::HashMap;

/// The distinct constants of a program.
#[derive(Default)]
pub(super) struct Constants {
    // bounded: the constants of one finite program.
    terms: Vec<RuleConstant>,
    // bounded: as `terms`.
    positions: HashMap<RuleConstant, usize>,
}
impl Constants {
    /// Those of a program, which keep their positions.
    pub fn of(terms: Vec<RuleConstant>) -> Self {
        let positions = terms.iter().cloned().zip(0..).collect();
        Self { terms, positions }
    }
    pub fn into_terms(self) -> Vec<RuleConstant> {
        self.terms
    }
    pub fn position(&mut self, term: RuleConstant) -> usize {
        *self.positions.entry(term).or_insert_with_key(|term| {
            self.terms.push(term.clone());
            self.terms.len() - 1
        })
    }
    /// A fact of data that belongs to the program. `None` if it is no triple.
    pub fn fact(&mut self, fact: &GroundAtom) -> Result<Option<Rule<usize>>, ConstantSymbol> {
        let signature = Signature::GRAPH.conclusion(fact.predicate.as_str());
        let (Some(relation), Some(terms)) = (signature, RuleConstant::fact(fact)?) else {
            return Ok(None);
        };
        let slots = terms.map(|term| Slot::Constant(self.position(term)));
        Ok(Some(Rule {
            id: RuleReference::Data,
            given: Vec::new(),
            head: Atom {
                relation,
                slots: slots.into(),
            },
            premises: Vec::new(),
            calculations: Vec::new(),
            negations: Vec::new(),
            creations: Vec::new(),
            grouping: None,
            only_rdf: false,
            restates: false,
            variables: 0,
        }))
    }
}

/// Numbers the variables and constants of one rule.
pub(super) struct Compiler<'a> {
    rule: RuleIndex,
    signature: &'a Signature<'a>,
    constants: &'a mut Constants,
    unfolded: &'a Unfolded<'a>,
    relations: &'a OwnRelations,
    focus: Option<&'a Focus>,
    /// A variable without a name stands for a triple term that the rule makes or takes
    /// apart.
    // bounded: the variables of one finite rule.
    variables: Vec<Option<VariableSymbol>>,
}
impl<'a> Compiler<'a> {
    pub const fn new(
        rule: RuleIndex,
        signature: &'a Signature<'a>,
        constants: &'a mut Constants,
        unfolded: &'a Unfolded<'a>,
        relations: &'a OwnRelations,
    ) -> Self {
        Self {
            rule,
            signature,
            constants,
            unfolded,
            relations,
            focus: None,
            variables: Vec::new(),
        }
    }
    pub fn for_focus(self, focus: Option<&'a Focus>) -> Self {
        Self { focus, ..self }
    }
    const fn unsupported(&self, feature: DatalogFeature) -> ProgramError {
        ProgramError::Unsupported {
            rule: self.rule,
            feature,
        }
    }
    const fn unknown(&self, part: RulePart) -> ProgramError {
        ProgramError::Unknown {
            rule: self.rule,
            part,
        }
    }
    const fn invalid(&self, constant: ConstantSymbol) -> ProgramError {
        ProgramError::InvalidConstant {
            rule: self.rule,
            constant,
        }
    }
    /// A rule for each atom of the head, all with the same premises.
    pub fn rules(
        mut self,
        id: RuleReference,
        rule: &datalog::Rule,
    ) -> Result<Vec<Rule<usize>>, ProgramError> {
        // The rule of a `GROUP` has nothing else in its body. A caller's rule can look the same,
        // but defines no group, and is refused below.
        let (body, group) = match (rule.body.as_slice(), self.unfolded.group(rule)) {
            ([Literal::Aggregate(body)], Some(group)) => (&body.inner_body, Some(group)),
            _ => (&rule.body, None),
        };
        // bounded: some per premise of one finite rule.
        let mut premises = Vec::with_capacity(body.len());
        // bounded: at most one per premise.
        let (mut negations, mut calculations) = (Vec::new(), Vec::new());
        let mut places = Places::default();
        for (index, literal) in body.iter().enumerate() {
            if let Some(group) = group
                && index == group.repeated(body)
            {
                // What comes first is a copy of the rule outside, with the same new terms.
                places.skip(group.first_new_term());
            }
            match literal {
                Literal::Positive(atom) => {
                    places.other_solutions();
                    let name = atom.predicate.as_str();
                    let relation = match self.relations.named(name) {
                        Some(known @ (Relation::Group(_) | Relation::Path(_))) => known,
                        _ => self.checked(self.signature.premise(name), atom)?,
                    };
                    self.pattern(relation, None, atom, &mut premises)?;
                }
                Literal::Negative(atom) => negations.push(self.negation(atom)?),
                Literal::Filter(filter) => {
                    let mut translator = Translator(|term: &Term| self.slot(term));
                    let condition = translator.filter(filter);
                    calculations.push(Calculation::Keep(self.checked_expression(condition)?));
                }
                Literal::Bind { var, expr } => {
                    let mut translator = Translator(|term: &Term| self.slot(term));
                    let value = translator.value(expr);
                    let mut value = self.checked_expression(value)?;
                    if let RuleReference::Program(rule) = id {
                        // What the premises so far bind makes a solution here. A later one
                        // can give it several values, and they share the new term.
                        let solution = self.solution(&premises)?;
                        value.own_new_terms(rule.get(), &mut places, &solution);
                    }
                    calculations.push(Calculation::Set(self.variable(var), value));
                }
                // Only the translation of a rule file can have groups.
                Literal::Aggregate(_) => {
                    return Err(self.unsupported(DatalogFeature::AggregateGroups));
                }
                #[expect(unreachable_patterns, reason = "a newer model can have more kinds")]
                _ => return Err(self.unknown(RulePart::Literal)),
            }
        }
        // A pattern can have the variable of a `SET` that stands before it.
        let mut bound = vec![false; self.variables.len()];
        premises
            .iter()
            .for_each(|premise| premise.learn(&mut bound));
        let calculations = calculations.into_iter();
        let calculations: Vec<_> = calculations
            .map(|calculation| calculation.with_known(|variable| bound[variable]))
            .collect();
        if let Some(feature) = rule.head_form().required_feature()
            && feature != DatalogFeature::ConjunctiveHeads
        {
            return Err(self.unsupported(feature));
        }
        let grouping = match group {
            Some(group) => {
                let grouping = group.grouping(|name| self.variable(name));
                Some(grouping.ok_or_else(|| self.unsupported(DatalogFeature::AggregateGroups))?)
            }
            None => None,
        };
        // bounded: the atoms of the head of one finite rule.
        let mut rules = Vec::new();
        for (_, atom) in rule.head.atoms() {
            let mut creations = Vec::new();
            let mut calculations = calculations.clone();
            let head = self.head(atom, &mut creations, &mut calculations)?;
            let mut rule = Rule {
                id,
                given: Vec::new(),
                head,
                premises: premises.clone(),
                calculations,
                negations: negations.clone(),
                creations,
                grouping: grouping.clone(),
                only_rdf: self.signature.is_translation,
                restates: false,
                variables: self.variables.len(),
            };
            if !rule.calculations.is_empty() {
                rule.test_directly(self.constants.position(RuleConstant::truth()));
            }
            rules.push(rule);
        }
        Ok(rules)
    }
    /// The focus node, and the variables to which some premises give a value.
    fn solution(&mut self, premises: &[Atom<usize>]) -> Result<Vec<Slot<usize>>, ProgramError> {
        let focus = self.focus;
        let node = focus.map(|focus| self.slot(&focus.node)).transpose()?;
        let mut bound = vec![false; self.variables.len()];
        premises
            .iter()
            .for_each(|premise| premise.learn(&mut bound));
        let is_own = |variable: usize| {
            let is_way = focus.is_some_and(|f| self.variables[variable].as_ref() == Some(&f.way));
            !is_way && node != Some(Slot::Variable(variable))
        };
        let bound = bound.into_iter().zip(0..);
        let bound = bound.filter(|(is_bound, variable)| *is_bound && is_own(*variable));
        let bound = bound.map(|(_, variable)| Slot::Variable(variable));
        Ok(node.into_iter().chain(bound).collect())
    }
    fn negation(&mut self, atom: &datalog::Atom) -> Result<Negation<usize>, ProgramError> {
        if atom
            .terms
            .iter()
            .any(|term| matches!(term, Term::TripleTerm(_)))
        {
            // Terms in it can be equal to others, so this is more than one row.
            return Err(self.unsupported(DatalogFeature::TripleTerms));
        }
        let name = atom.predicate.as_str();
        let relation = match self.relations.named(name) {
            Some(relation) => relation,
            None => self.checked(self.signature.premise(name), atom)?,
        };
        // Only facts can be looked at in this way.
        if !matches!(
            relation,
            Relation::Triple | Relation::Input | Relation::Own(_)
        ) {
            return Err(self.unsupported(DatalogFeature::StratifiedNegation));
        }
        let slots = atom.terms.iter().map(|term| self.slot(term));
        let slots = slots.collect::<Result<_, _>>()?;
        Ok(Negation {
            atom: Atom { relation, slots },
            watched: None,
        })
    }
    /// An expression whose regular expressions are valid, as far as the rule has them.
    fn checked_expression(
        &self,
        translated: Result<Expression<Slot<usize>>, UnsupportedExpression<ProgramError>>,
    ) -> Result<Expression<Slot<usize>>, ProgramError> {
        let expression = translated.map_err(|error| match error {
            UnsupportedExpression::Feature(feature) => self.unsupported(feature),
            UnsupportedExpression::Operand(error) => error,
        })?;
        let text = |slot: &'_ Slot<usize>| match slot {
            Slot::Constant(position) => self.constants.terms[*position].plain_text(),
            Slot::Variable(_) => None,
        };
        let checked = expression.check_patterns(&text);
        checked.map_err(|error| ProgramError::InvalidPattern {
            rule: self.rule,
            reason: error.to_string(),
        })?;
        Ok(expression)
    }
    /// A pattern, and after it one for each triple term in it. `term` is the variable of
    /// the triple term that the pattern is about.
    ///
    /// A triple term without variables is a pattern too, because terms in it can be equal
    /// to other terms.
    fn pattern(
        &mut self,
        relation: Relation,
        term: Option<usize>,
        atom: &datalog::Atom,
        premises: &mut Vec<Atom<usize>>,
    ) -> Result<(), ProgramError> {
        let mut slots: Vec<_> = term.into_iter().map(Slot::Variable).collect();
        let mut quoted = Vec::new();
        for term in &atom.terms {
            slots.push(match term {
                Term::TripleTerm(atom) => {
                    let variable = self.unnamed();
                    quoted.push((variable, atom));
                    Slot::Variable(variable)
                }
                term => self.slot(term)?,
            });
        }
        premises.push(Atom { relation, slots });
        for (variable, atom) in quoted {
            // What it contains is a triple, whatever relation has the term.
            self.checked(Relation::named(atom.predicate.as_str()), atom)?;
            self.pattern(Relation::TripleTerm, Some(variable), atom, premises)?;
        }
        Ok(())
    }
    fn head(
        &mut self,
        atom: &datalog::Atom,
        creations: &mut Vec<Creation<usize>>,
        calculations: &mut Vec<Calculation<usize>>,
    ) -> Result<Atom<usize>, ProgramError> {
        let name = atom.predicate.as_str();
        let relation = match self.relations.named(name) {
            Some(relation) => relation,
            None => self.checked(self.signature.conclusion(name), atom)?,
        };
        let creates = matches!(self.signature.head, Head::TripleOfNewTerms);
        let mut slots = Vec::with_capacity(atom.terms.len());
        for term in &atom.terms {
            slots.push(match term {
                Term::TripleTerm(quoted) if creates => {
                    // A nested term is made before the one that contains it.
                    let triple = self.head(quoted, creations, calculations)?;
                    let variable = self.unnamed();
                    creations.push(Creation { variable, triple });
                    Slot::Variable(variable)
                }
                Term::TripleTerm(_) if self.signature.is_translation => match self.quoted(term)? {
                    Expression::Operand(constant) => constant,
                    made => {
                        let variable = self.unnamed();
                        calculations.push(Calculation::Set(variable, made));
                        Slot::Variable(variable)
                    }
                },
                term => self.slot(term)?,
            });
        }
        Ok(Atom { relation, slots })
    }
    /// A term of a head: a constant or variable, or how to make the triple term.
    ///
    /// Terms are at most as deep as the shared model allows.
    fn quoted(&mut self, term: &Term) -> Result<Expression<Slot<usize>>, ProgramError> {
        if let Term::TripleTerm(atom) = term
            && RuleConstant::quoted(atom)
                .map_err(|constant| self.invalid(constant))?
                .is_none()
        {
            self.checked(Relation::named(atom.predicate.as_str()), atom)?;
            let parts = atom.terms.iter().map(|part| self.quoted(part));
            let parts = parts.collect::<Result<_, _>>()?;
            return Ok(Expression::Call(Function::Triple, parts));
        }
        self.slot(term).map(Expression::Operand)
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
        let constant = match term {
            Term::Constant(symbol) => RuleConstant::of(symbol).map(Some),
            Term::Variable(variable) => return Ok(Slot::Variable(self.variable(variable))),
            Term::TripleTerm(quoted) => RuleConstant::quoted(quoted),
            Term::Skolem { .. } => {
                return Err(self.unsupported(DatalogFeature::SkolemGeneration));
            }
            #[expect(unreachable_patterns, reason = "a newer model can have more kinds")]
            _ => return Err(self.unknown(RulePart::Term)),
        };
        match constant.map_err(|constant| self.invalid(constant))? {
            Some(constant) => Ok(Slot::Constant(self.constants.position(constant))),
            None => Err(self.unsupported(DatalogFeature::TripleTerms)),
        }
    }
    fn unnamed(&mut self) -> usize {
        self.variables.push(None);
        self.variables.len() - 1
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
