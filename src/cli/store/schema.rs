//! Closes the schema before the data, when the graph allows it.
//!
//! The general evaluator applies every rule in rounds. For most graphs three passes
//! over the data are enough, once the schema statements are complete. This is only
//! an order in which the same rules are applied, so nothing false can be derived;
//! what has to be checked is that nothing is missing.
//!
//! A *schema statement* is one that a rule reads as its schema premise: any `domain`,
//! `range`, `subPropertyOf` or `subClassOf` statement, and a typing by one of the
//! trigger classes (`Class`, `Property`, `Datatype`, `ContainerMembershipProperty`).
//!
//! 1. The rules with only schema premises, and every other rule limited to
//!    conclusions that can lead to a schema statement, run to their fixpoint. Data can
//!    lead to schema statements here: the limits are premises, not a list of names.
//! 2. `rdfs7` once: subproperties are transitively closed, so once reaches every one.
//! 3. `rdf1`, `rdfs2`, `rdfs3`, `rdfs4a` and `rdfs4b` once, over the data and the
//!    rows of step 2.
//! 4. `rdfs9` once: subclasses are transitively closed.
//!
//! Afterwards the rows are a fixpoint if all of this holds, and it is checked on the
//! rows themselves:
//!
//! - Steps 2 to 4 added no schema statement. Then every rule with a schema premise
//!   saw all of them. A property that became a predicate in step 2 only, and was not
//!   known to be a `Property`, is such an addition: `rdf1` in step 3 finds it.
//! - `rdf:type` has no other superproperty, and no domain or range except
//!   `rdfs:Resource` and `rdfs:Class`. Steps 3 and 4 only add typings, so nothing else
//!   applies `rdfs7`, `rdfs2` or `rdfs3` to what they add. Their subjects occurred
//!   before, so they have the type `rdfs:Resource`. Their classes occurred before
//!   step 3, too: they are objects of `domain`, `range` or `subClassOf`, or
//!   `rdfs:Resource` itself, which step 1 gives a typing. So `rdfs4b` saw them all.
//! - If `rdf:type` has the range `rdfs:Class`, so have those three properties. Then
//!   those classes already have the type `rdfs:Class`.
//!
//! Otherwise the general evaluator starts from the rows that there are.
use super::{
    derive::{Atom, Operand, Rule},
    handle::Handle,
    relation::View,
};
use crate::{
    cli::id::Id,
    reasoning::{bulk::Review, bulk::RuleRound},
};
use rdf_reasoning::RuleId;
use std::{collections::VecDeque, io, sync::Arc};

struct Vocabulary {
    rdf_type: Id,
    subclass: Id,
    subproperty: Id,
    domain: Id,
    range: Id,
    class: Id,
    resource: Id,
    // bounded: one per rule that reads typings by a fixed class.
    triggers: Vec<Id>,
}
impl Vocabulary {
    fn new(rules: &[Rule]) -> Option<Self> {
        let constant = |operand: Operand| match operand {
            Operand::Constant(id) => Some(id),
            Operand::Variable(_) => None,
        };
        let rule = |id: RuleId| rules.iter().find(|rule| rule.id == Some(id));
        let trigger = |id: RuleId| constant(rule(id)?.body[0][2]);
        Some(Self {
            rdf_type: constant(rule(RuleId::Rdfs9)?.head[1])?,
            subclass: constant(rule(RuleId::Rdfs11)?.head[1])?,
            subproperty: constant(rule(RuleId::Rdfs5)?.head[1])?,
            domain: constant(rule(RuleId::Rdfs2)?.body[0][1])?,
            range: constant(rule(RuleId::Rdfs3)?.body[0][1])?,
            class: trigger(RuleId::Rdfs8)?,
            resource: constant(rule(RuleId::Rdfs8)?.head[2])?,
            triggers: vec![
                trigger(RuleId::Rdfs6)?,
                trigger(RuleId::Rdfs8)?,
                trigger(RuleId::Rdfs12)?,
                trigger(RuleId::Rdfs13)?,
            ],
        })
    }
    fn relations(&self) -> [Id; 4] {
        [self.domain, self.range, self.subproperty, self.subclass]
    }
    /// Rules limited to conclusions that can lead to a schema statement.
    fn guarded(&self, rules: &[Rule]) -> Option<Vec<Rule>> {
        let rule = |id: RuleId| rules.iter().find(|rule| rule.id == Some(id));
        // The variables of the shared rules stay; the added ones come after them.
        let class = Operand::Variable(4);
        let below = |term: Operand, trigger: Id| -> Atom {
            [
                term,
                Operand::Constant(self.subclass),
                Operand::Constant(trigger),
            ]
        };
        let mut guarded = Vec::new();
        // `rdfs:Resource` can occur for the first time in what these two derive.
        let subject = rule(RuleId::Rdfs4a)?;
        guarded.push(subject.with(subject.head[0], self.rdf_type)?);
        let object = rule(RuleId::Rdfs4b)?;
        let of_type = object.with(object.body[0][1], self.rdf_type)?;
        guarded.push(of_type.with(object.head[0], self.resource)?);
        let subproperty = rule(RuleId::Rdfs7)?;
        for relation in self.relations().into_iter().chain([self.rdf_type]) {
            guarded.push(subproperty.with(subproperty.head[1], relation)?);
        }
        for trigger in &self.triggers {
            let subclass = rule(RuleId::Rdfs9)?;
            guarded.push(subclass.with(subclass.head[2], *trigger)?);
            for id in [RuleId::Rdfs2, RuleId::Rdfs3] {
                let typing = rule(id)?;
                // That a class is below itself can follow from this conclusion only.
                guarded.push(typing.with(typing.head[2], *trigger)?);
                guarded.push(typing.guarded_by([below(typing.head[2], *trigger)]));
            }
            for relation in [self.domain, self.range] {
                let typed = |class| [subproperty.head[1], Operand::Constant(relation), class];
                let direct = typed(Operand::Constant(*trigger));
                guarded.push(subproperty.guarded_by([direct]));
                guarded.push(subproperty.guarded_by([typed(class), below(class, *trigger)]));
            }
        }
        Some(guarded)
    }
    /// Whether the rows of `view` are a fixpoint, when the schema was that of `schema`.
    async fn is_closed(&self, handle: &Handle, view: &View, schema: &View) -> io::Result<bool> {
        let relations = self.relations().map(|p| [None, Some(p), None]);
        let typings = self.triggers.iter();
        let typings = typings.map(|class| [None, Some(self.rdf_type), Some(*class)]);
        for pattern in relations.into_iter().chain(typings) {
            let mut added = handle.scan(view.added(schema), pattern);
            let mut rows = Vec::new();
            while added.next(&mut rows).await? {
                if !rows.is_empty() {
                    return Ok(false);
                }
            }
        }
        let mut typed_by_class = false;
        // bounded: three relations.
        let mut ranges = Vec::new();
        for relation in [self.subproperty, self.domain, self.range] {
            let mut rows = Vec::new();
            let mut all = handle.scan(view.runs(), [None, Some(relation), None]);
            while all.next(&mut rows).await? {
                for [subject, _, object] in rows.drain(..) {
                    if relation == self.range && object == self.class {
                        typed_by_class |= subject == self.rdf_type;
                        if [self.domain, self.range, self.subclass].contains(&subject) {
                            ranges.push(subject);
                        }
                        continue;
                    }
                    let expected = if relation == self.subproperty {
                        self.rdf_type
                    } else {
                        self.resource
                    };
                    if subject == self.rdf_type && object != expected {
                        return Ok(false);
                    }
                }
            }
        }
        ranges.sort_unstable();
        ranges.dedup();
        Ok(!typed_by_class || ranges.len() == 3)
    }
}

/// The passes over one graph.
pub(in crate::cli) struct SchemaFirst {
    vocabulary: Vocabulary,
    // bounded: the executable rules, and a fixed number for each trigger class.
    schema: Vec<Rule>,
    // bounded: three passes.
    data: VecDeque<Vec<Rule>>,
    pub hidden: Arc<[[Id; 3]]>,
    pub review: Option<Review<Id>>,
    /// What the last pass read.
    last: Option<View>,
    /// The rows with which the schema was complete.
    closed: Option<View>,
}
/// What to do after a pass.
pub(in crate::cli) enum Pass {
    Rules(Vec<Rule>, Option<View>),
    /// The view is a fixpoint of all rules.
    Closed(View),
    /// Something is missing.
    Incomplete,
}
impl SchemaFirst {
    /// `None` for a selection of rules without one that the passes need.
    pub fn new(round: &RuleRound<'_, impl super::AsView>) -> Option<Self> {
        // bounded: the executable rules.
        let rules: Vec<_> = round.clauses.iter().map(Rule::compiled).collect();
        let vocabulary = Vocabulary::new(&rules)?;
        let select = |wanted: &[RuleId]| -> Vec<Rule> {
            let selected = rules
                .iter()
                .filter(|r| r.id.is_some_and(|id| wanted.contains(&id)));
            selected.cloned().collect()
        };
        use RuleId::{
            Rdf1, Rdfs2, Rdfs3, Rdfs4a, Rdfs4b, Rdfs5, Rdfs6, Rdfs7, Rdfs8, Rdfs9, Rdfs10, Rdfs11,
            Rdfs12, Rdfs13,
        };
        let known = [
            Rdf1, Rdfs2, Rdfs3, Rdfs4a, Rdfs4b, Rdfs5, Rdfs6, Rdfs7, Rdfs8, Rdfs9, Rdfs10, Rdfs11,
            Rdfs12, Rdfs13,
        ];
        if select(&known).len() != rules.len() || rules.len() != known.len() {
            return None;
        }
        let mut schema = select(&[Rdf1, Rdfs5, Rdfs6, Rdfs8, Rdfs10, Rdfs11, Rdfs12, Rdfs13]);
        schema.extend(vocabulary.guarded(&rules)?);
        Some(Self {
            vocabulary,
            schema,
            data: VecDeque::from([
                select(&[Rdfs7]),
                select(&[Rdf1, Rdfs2, Rdfs3, Rdfs4a, Rdfs4b]),
                select(&[Rdfs9]),
            ]),
            hidden: round.hidden.clone(),
            review: round.review.clone(),
            last: None,
            closed: None,
        })
    }
    /// The next pass over `view`, which has the rows of all passes until now.
    pub async fn next(&mut self, handle: &Handle, view: View) -> io::Result<Pass> {
        if self.closed.is_none() {
            let earlier = self.last.replace(view.clone());
            let finished = earlier.as_ref().is_some_and(|earlier| {
                let added = view.added(earlier);
                added.iter().all(|run| run.is_empty())
            });
            if !finished {
                return Ok(Pass::Rules(self.schema.clone(), earlier));
            }
            self.closed = Some(view.clone());
        }
        if let Some(rules) = self.data.pop_front() {
            return Ok(Pass::Rules(rules, None));
        }
        let schema = self.closed.as_ref().unwrap_or(&view);
        if self.vocabulary.is_closed(handle, &view, schema).await? {
            Ok(Pass::Closed(view))
        } else {
            Ok(Pass::Incomplete)
        }
    }
}
