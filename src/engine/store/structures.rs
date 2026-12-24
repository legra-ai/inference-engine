//! What the triple terms of a graph are made of, for rules that look into them.
use super::{
    Env,
    graph::Graph,
    key::{Key, Order},
    lexicon::TermSession,
    named::Named,
    relation::Relation,
    run::{KeySession, Keys},
};
use crate::{
    engine::id::{Id, TermClass},
    reasoning::program::{self, Atom, Rule, Slot},
};
use sort_governor::ColumnRun;
use std::{borrow::Cow, io, sync::Arc};

/// Triple terms, sorted.
type Terms = ColumnRun<[u64; 1], 1, Env>;

/// What a row says about a triple term. It has the place of the predicate.
///
/// A triple term `t` has one row `t, Structure, w`, and `w` has a row for each component.
/// The name `w` belongs to `t` alone and is no term, so it stays when equality makes `t`
/// the same as another triple term. The components of the two are then never mixed.
///
/// The rows are found from both sides: the components of a term, and the terms with a
/// component. So a rule does not have to read each triple term to find those that match.
#[derive(Clone, Copy)]
enum Part {
    Structure = 1,
    Subject,
    Predicate,
    Object,
}
impl Part {
    const COMPONENTS: [Self; 3] = [Self::Subject, Self::Predicate, Self::Object];
    fn id(self) -> Id {
        Self::name(self as u64).expect("the first ordinals fit in an identifier")
    }
    fn name(ordinal: u64) -> Option<Id> {
        Id::new(ordinal, TermClass::Structure)
    }
    /// The rows of a triple term with these components.
    fn rows(term: Id, components: [Id; 3]) -> [Key; 4] {
        let structure = Self::name(term.ordinal()).expect("the term has the same ordinal");
        let row = |s, part: Self, o| Key::new(Order::Pos, [s, part.id(), o]);
        let [subject, predicate, object] = components;
        [
            row(term, Self::Structure, structure),
            row(structure, Self::Subject, subject),
            row(structure, Self::Predicate, predicate),
            row(structure, Self::Object, object),
        ]
    }
}

impl Rule<Id> {
    /// The same rule over rows of three fields: a premise about a triple term becomes four,
    /// for the rows that [`Graph::open_triple_terms`] makes.
    pub(super) fn over_rows(&self) -> Cow<'_, Self> {
        if !self.reads_triple_terms() {
            return Cow::Borrowed(self);
        }
        let mut variables = self.variables;
        // bounded: four for each premise of one finite rule.
        let mut premises = Vec::with_capacity(4 * self.premises.len());
        for premise in &self.premises {
            if premise.relation != program::Relation::TripleTerm {
                premises.push(premise.clone());
                continue;
            }
            let [term, components @ ..] = *premise.fields::<4>();
            let structure = Slot::Variable(variables);
            variables += 1;
            let atom = |subject, part: Part, object| Atom {
                relation: program::Relation::TripleTerm,
                slots: vec![subject, Slot::Constant(part.id()), object],
            };
            premises.push(atom(term, Part::Structure, structure));
            let components = Part::COMPONENTS.into_iter().zip(components);
            premises.extend(components.map(|(part, component)| atom(structure, part, component)));
        }
        Cow::Owned(Self {
            premises,
            variables,
            ..self.clone()
        })
    }
}

impl Graph {
    /// Look up what each triple term of the graph is made of, at any depth, and also those
    /// that the rule files name, if a rule asks. Rules make no new ones, so this is done
    /// once, before they run.
    pub async fn open_triple_terms(&mut self) -> io::Result<()> {
        let named = self.handle.0.named.get().filter(|named| named.opens);
        let Some(named) = named.map(Named::triple_terms) else {
            return Ok(());
        };
        self.settle().await?;
        let env = self.env().clone();
        let mut found: TermSession = env.sort();
        found.extend(&Self::triple_terms(named.into_iter())).await?;
        for (_, keys) in self.relation.runs() {
            let mut rows = keys.cursor();
            while let Some(keys) = rows.next().await? {
                let terms = keys.iter().flat_map(|key| key.triple(Order::Pos));
                found.extend(&Self::triple_terms(terms)).await?;
            }
        }
        // bounded: one run for each level of nesting, which `--max-depth` limits.
        let mut opened: Vec<Terms> = Vec::new();
        let mut rows: KeySession = env.sort();
        loop {
            let level = found.finish().await?;
            if level.is_empty() {
                break;
            }
            opened.push(level.clone());
            found = env.sort();
            for terms in &opened {
                found = found.without(terms.clone());
            }
            self.open(&level, &mut rows, &mut found).await?;
        }
        let mut structures = Relation::default();
        structures.push(&env, rows.finish().await?).await?;
        self.structures = Some(structures);
        Ok(())
    }
    /// Add the rows of some triple terms, and find the ones in them.
    async fn open(
        &self,
        terms: &Terms,
        rows: &mut KeySession,
        found: &mut TermSession,
    ) -> io::Result<()> {
        let lexicon = &self.handle.0.lexicon;
        let mut terms = terms.cursor();
        while let Some(group) = lexicon.next_group(&mut terms).await? {
            let components = lexicon.components_of(&group).await?;
            let new = group.iter().zip(&components);
            // bounded: four for each term of the group.
            let new: Vec<_> = new.flat_map(|(term, of)| Part::rows(*term, *of)).collect();
            rows.extend(&new).await?;
            let inner = components.into_iter().flatten();
            found.extend(&Self::triple_terms(inner)).await?;
        }
        Ok(())
    }
    /// The triple terms among some terms, without repeating the last one.
    fn triple_terms(terms: impl Iterator<Item = Id>) -> Vec<[u64; 1]> {
        // bounded: the given terms, which are those of one block at most.
        let mut found: Vec<_> = terms
            .filter(|term| term.class() == TermClass::Triple)
            .map(|term| [term.number()])
            .collect();
        found.dedup();
        found
    }
}
impl Relation {
    /// Replace terms by their representatives in the rows about triple terms. The changed
    /// rows count as new, since rules match them in another way.
    pub(super) async fn rename_structures(
        &mut self,
        env: &Arc<Env>,
        renames: &super::equality::Pairs,
        limit: usize,
    ) -> io::Result<()> {
        let none: Keys = env.sort_few().finish().await?;
        let moved = self.rename(env, renames, none, limit).await?;
        self.push(env, moved).await
    }
}
