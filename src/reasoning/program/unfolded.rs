//! Puts the rule of a relation in the place where other rules read the relation, and gives
//! each `GROUP` a relation.
use super::{
    Grouping, OwnRelations, RuleReference,
    own::{GATHERED, PATHS},
};
use datalog_structural_model::{
    AggregateBody, Atom, Literal, PredicateSymbol, Program, Rule, RuleHead, RuleIndex, Term,
    VariableSymbol,
};
use rdf_reasoning::TRIPLE_RELATION;
use std::borrow::Cow;

/// The rules of a translation, of which none reads a relation of its own as a premise that
/// has to match.
///
/// A translation gives the solutions of the first part of a rule a relation if something
/// inside a `NOT` reads them. It has one rule and the names of the variables there, so the
/// body of that rule can stand where the relation is read. The run then has no rows for it,
/// at the price of matching that part of the rule once more.
///
/// A `GROUP` is the other way around. It becomes a rule of its own, whose relation has one row
/// for each group. That rule belongs to a lower stratum, so the groups are complete before
/// another rule reads them. If the group is over a relation that several rules fill, it gets a rule
/// for each of these, and all of them put their matches into the same groups.
pub(super) struct Unfolded<'a> {
    /// The rules, each with its place in the program.
    // bounded: the rules of one finite program.
    rules: Vec<(RuleIndex, Cow<'a, Rule>)>,
    // bounded: the groups of one finite program.
    groups: Vec<Grouped>,
}
/// The relation of a `GROUP`.
pub(super) struct Grouped {
    number: usize,
    rule: RuleReference,
    /// The keys, and then the results.
    atom: Atom,
    /// What the rule files say, before anything is unfolded.
    body: AggregateBody,
    /// The variables that make a solution.
    // bounded: the variables of one finite rule.
    solution: Vec<VariableSymbol>,
    /// What fills its relation, if several rules do.
    // bounded: the rules of one finite program.
    sources: Vec<Source>,
    /// The number of the first of these, among the groups and all sources.
    first_source: usize,
}
/// One rule of a relation that several rules fill.
#[derive(Clone)]
struct Source {
    relation: Atom,
    body: Vec<Literal>,
    /// How many of its literals repeat what the rule has before the group.
    repeated: usize,
}
impl<'a> Unfolded<'a> {
    /// Every rule as it is.
    pub fn unchanged(program: &'a Program) -> Self {
        let rules = program.rules.iter().enumerate();
        Self {
            rules: rules
                .map(|(index, rule)| (RuleIndex::new(index), Cow::Borrowed(rule)))
                .collect(),
            groups: Vec::new(),
        }
    }
    /// `name` tells which rules of the translation come from one rule.
    pub fn of(program: &'a Program, name: impl Fn(RuleIndex) -> RuleReference) -> Self {
        let mut unfolded = Self::unchanged(program);
        unfolded.take_out_groups(name);
        // bounded: the relations of one finite program.
        let mut read: Vec<Atom> = Vec::new();
        // bounded: the rules of one finite program.
        let mut sources: Vec<Source> = Vec::new();
        for place in 0..unfolded.rules.len() {
            // The rule of a relation comes before those that read it, so it is unfolded.
            let rule = &unfolded.rules[place].1;
            let gathered = match &rule.head {
                RuleHead::Atom(head) if Self::is_gathered(head) => Some(head.clone()),
                _ => None,
            };
            let before = rule.body.len();
            let first = rule.body.first();
            // It starts with the relation that has what comes before the group.
            let goes_on = first.is_some_and(
                |first| matches!(first, Literal::Positive(atom) if unfolded.is_inlined(atom)),
            );
            let body = match rule.body.as_slice() {
                [Literal::Aggregate(group)] => {
                    let inner = unfolded.unfold(&group.inner_body, place, &mut read);
                    inner.map(|inner_body| {
                        vec![Literal::Aggregate(AggregateBody {
                            inner_body,
                            ..group.clone()
                        })]
                    })
                }
                body => unfolded.unfold(body, place, &mut read),
            };
            if let Some(body) = body {
                unfolded.rules[place].1.to_mut().body = body;
            }
            if let Some(relation) = gathered {
                let body = unfolded.rules[place].1.body.clone();
                sources.push(Source {
                    relation,
                    repeated: match goes_on {
                        true => body.len() + 1 - before,
                        false => 0,
                    },
                    body,
                });
            }
        }
        unfolded.gather(sources);
        unfolded
            .rules
            .retain(|(_, rule)| !matches!(&rule.head, RuleHead::Atom(head) if read.contains(head)));
        unfolded
    }
    fn is_gathered(atom: &Atom) -> bool {
        atom.predicate.as_str().starts_with(GATHERED)
    }
    /// Give each group over a relation that several rules fill the bodies of these rules, one at
    /// a time. All of them say with the same variables what they put into the relation.
    fn gather(&mut self, sources: Vec<Source>) {
        let rules = std::mem::take(&mut self.rules);
        // Each has new terms of its own.
        let mut first_new_term = self.groups.len();
        for (origin, rule) in rules {
            let relation = match rule.body.as_slice() {
                [Literal::Aggregate(group)] => match group.inner_body.as_slice() {
                    [Literal::Positive(atom)] if Self::is_gathered(atom) => Some((group, atom)),
                    _ => None,
                },
                _ => None,
            };
            let Some((group, relation)) = relation else {
                let is_source =
                    matches!(&rule.head, RuleHead::Atom(head) if Self::is_gathered(head));
                if !is_source {
                    self.rules.push((origin, rule));
                }
                continue;
            };
            let found = sources.iter().filter(|source| source.relation == *relation);
            let found: Vec<_> = found.cloned().collect();
            for source in &found {
                let body = AggregateBody {
                    inner_body: source.body.clone(),
                    ..group.clone()
                };
                let rule = Rule::new(rule.head.clone(), vec![Literal::Aggregate(body)]);
                self.rules.push((origin, Cow::Owned(rule)));
            }
            let mut groups = self.groups.iter_mut();
            let known = groups.find(|known| rule.head == RuleHead::Atom(known.atom.clone()));
            if let Some(known) = known {
                known.first_source = first_new_term;
                first_new_term += found.len();
                known.sources = found;
            }
        }
    }
    /// The body of a rule at some place without relations of the program, but for those of
    /// groups and paths. `None` if it has none.
    fn unfold(&self, body: &[Literal], place: usize, read: &mut Vec<Atom>) -> Option<Vec<Literal>> {
        let mut unfolded = Vec::new();
        let mut is_changed = false;
        for literal in body {
            let definition = match literal {
                Literal::Positive(atom) if self.is_inlined(atom) => self.definition(atom, place),
                _ => None,
            };
            let Some((atom, definition)) = definition else {
                unfolded.push(literal.clone());
                continue;
            };
            unfolded.extend(definition.iter().cloned());
            read.push(atom.clone());
            is_changed = true;
        }
        is_changed.then_some(unfolded)
    }
    /// Whether the atom is about a relation of the program that is no group and no path, whose
    /// rules are recursive. An equal pattern for facts can be the head of a rule too, but others can
    /// also conclude such facts.
    fn is_inlined(&self, atom: &Atom) -> bool {
        atom.predicate.as_str() != TRIPLE_RELATION
            && !atom.predicate.as_str().starts_with(PATHS)
            && !Self::is_gathered(atom)
            && !self.groups.iter().any(|group| group.atom == *atom)
    }
    /// Give each `GROUP` a relation, and a rule for it before the first one that has it. A
    /// translation can repeat the first part of a rule, and then its groups have one relation.
    /// Equal groups of two rules do not, since each makes its own new terms.
    fn take_out_groups(&mut self, name: impl Fn(RuleIndex) -> RuleReference) {
        let rules = std::mem::take(&mut self.rules);
        for (origin, mut rule) in rules {
            let rule_name = name(origin);
            for place in 0..rule.body.len() {
                let Literal::Aggregate(body) = &rule.body[place] else {
                    continue;
                };
                let mut known = self.groups.iter();
                let atom = match known.find(|group| group.rule == rule_name && group.body == *body)
                {
                    Some(group) => group.atom.clone(),
                    None => {
                        let group = Grouped::new(self.groups.len(), rule_name, body);
                        let atom = group.atom.clone();
                        let body = vec![Literal::Aggregate(group.body.clone())];
                        let rule = Rule::new(atom.clone(), body);
                        self.rules.push((origin, Cow::Owned(rule)));
                        self.groups.push(group);
                        atom
                    }
                };
                rule.to_mut().body[place] = Literal::Positive(atom);
            }
            self.rules.push((origin, rule));
        }
    }
    /// The relations of the program.
    pub fn relations(&self) -> OwnRelations {
        let groups = self.groups.iter();
        let groups = groups.map(|group| group.atom.predicate.as_str());
        OwnRelations::of(&self.program(), &groups.collect::<Vec<_>>())
    }
    /// The group that a rule of this program defines.
    pub fn group(&self, rule: &Rule) -> Option<&Grouped> {
        let RuleHead::Atom(head) = &rule.head else {
            return None;
        };
        self.groups.iter().find(|group| group.atom == *head)
    }
    /// The body of the rule before this place that has exactly this atom as its head.
    fn definition(&self, atom: &Atom, place: usize) -> Option<(&Atom, &[Literal])> {
        self.rules[..place].iter().find_map(|(_, rule)| {
            let RuleHead::Atom(head) = &rule.head else {
                return None;
            };
            (head == atom).then_some((head, rule.body.as_slice()))
        })
    }
    pub fn program(&self) -> Program {
        let rules = self.rules.iter();
        Program {
            rules: rules.map(|(_, rule)| rule.clone().into_owned()).collect(),
        }
    }
    /// The place of a rule in the program that this was made from.
    pub fn origin(&self, rule: usize) -> RuleIndex {
        self.rules[rule].0
    }
}
impl Grouped {
    fn new(number: usize, rule: RuleReference, body: &AggregateBody) -> Self {
        let results = body.bindings.iter().map(|binding| &binding.result_var);
        let columns = body.group_by().iter().chain(results);
        Self {
            atom: Atom {
                predicate: PredicateSymbol::new(format!("urn:inference-engine:group:{number}")),
                terms: columns.cloned().map(Term::Variable).collect(),
            },
            number,
            rule,
            sources: Vec::new(),
            first_source: 0,
            solution: body.inner_bound_variables().into_iter().collect(),
            body: body.clone(),
        }
    }
    pub fn grouping(&self, variable: impl FnMut(&VariableSymbol) -> usize) -> Option<Grouping> {
        Grouping::new(&self.body, &self.solution, variable)
    }
    /// How many literals of the unfolded body stand for the first one of the group. They
    /// repeat what the rule has before the group.
    pub fn repeated(&self, unfolded: &[Literal]) -> usize {
        if let Some(place) = self.source(unfolded) {
            return self.sources[place].repeated;
        }
        let first = self.body.inner_body.first();
        match first == unfolded.first() {
            true => 0,
            false => unfolded.len() + 1 - self.body.inner_body.len(),
        }
    }
    fn source(&self, unfolded: &[Literal]) -> Option<usize> {
        let mut sources = self.sources.iter();
        sources.position(|source| source.body == *unfolded)
    }
    /// The number of the first new term of a rule of the group. A rule has far fewer outside of it.
    pub fn first_new_term(&self, unfolded: &[Literal]) -> usize {
        let source = self.source(unfolded);
        let number = source.map_or(self.number, |place| self.first_source + place);
        (number + 1) << 16
    }
}
