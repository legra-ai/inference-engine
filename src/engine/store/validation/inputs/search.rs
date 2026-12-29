//! Collects the statements about shapes and rules.
use super::{InputShapesError, named_graphs::Predicates, names::Names};
use crate::{
    engine::{
        id::{Id, TermClass},
        rdf::TermSyntax,
        store::{
            Env, Handle,
            emit::QuadRow,
            key::{KeyRange, Order},
            paths::Joined,
            run::Run,
            texts::TextReader,
        },
    },
    shacl::{GraphTooLarge, ShapesGraph, vocabulary as v},
};
use rdf_structural_model::Term;
use sort_governor::ColumnRun;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
};

/// Collects the statements about shapes.
pub(super) struct Search<'a> {
    pub(super) env: &'a Arc<Env>,
    pub(super) names: &'a Names,
    pub(super) runs: Vec<Arc<Run>>,
    /// The named graphs, of which `runs` has only what means something for all shapes.
    pub(super) quads: Option<ColumnRun<QuadRow, 4, Env>>,
    /// Subject, predicate and object.
    // bounded: `ShapesGraph::MOST`.
    pub(super) found: BTreeSet<[u64; 3]>,
    // bounded: by the statements.
    pub(super) shapes: HashSet<u64>,
    /// Nodes that `found` says nothing about, but other statements do.
    // bounded: by the statements.
    pub(super) described: Vec<u64>,
}
impl Search<'_> {
    pub(super) async fn collect(
        &mut self,
        predicates: &Predicates,
    ) -> Result<(), InputShapesError> {
        let kinds = self.classes(&Names::KINDS).await?;
        self.typed(&kinds, |_, _| true).await?;
        for predicate in predicates.of(true) {
            self.statements(predicate, None, |_, _| true).await?;
        }
        for [subject, ..] in &self.found {
            self.shapes.insert(*subject);
        }
        // A class that is a shape is for its instances.
        let classes = self.classes(&[v::CLASS, v::SHAPE_CLASS]).await?;
        self.typed(&classes, |search, subject| search.shapes.contains(&subject))
            .await?;
        for predicate in predicates.of(false) {
            let is_shape = |search: &Self, subject| search.shapes.contains(&subject);
            self.statements(predicate, None, is_shape).await?;
        }
        let mut described = HashSet::new();
        for predicate in &predicates.describing {
            described.extend(self.statements(*predicate, None, |_, _| true).await?);
        }
        described.retain(|subject| !self.shapes.contains(subject));
        if !described.is_empty()
            && let Some(reifies) = self.names.get(v::REIFIES)
        {
            let is_it = |_: &Self, subject| described.contains(&subject);
            self.statements(reifies, None, is_it).await?;
        }
        if self.found.iter().any(|row| self.names.has_long_path(*row)) {
            for kind in v::PATH_KINDS {
                if let Some(kind) = self.names.get(kind) {
                    self.statements(kind, None, |_, _| true).await?;
                }
            }
        }
        if !self.found.is_empty()
            && let Some(entailment) = self.names.get(v::ENTAILMENT)
        {
            self.statements(entailment, None, |_, _| true).await?;
        }
        let has_rules = self.has_rules().await?;
        let calculates = self.calculates();
        if has_rules || calculates || self.has_queries().await? {
            // A shape in `sh:or` can have nothing but the values of parameters.
            self.lists(predicates).await?;
            self.declarations().await?;
        }
        if has_rules || calculates {
            for predicate in &predicates.expressing {
                self.statements(*predicate, None, |_, _| true).await?;
            }
            self.functions(predicates).await?;
        } else {
            self.bodies_of_shapes().await?;
        }
        self.superclasses().await?;
        self.types_of_closed().await?;
        self.lists(predicates).await
    }
    /// Take what says which types have the properties of shapes, if a shape is closed by types.
    async fn types_of_closed(&mut self) -> Result<(), InputShapesError> {
        let names = [v::CLOSED, v::BY_TYPES].map(|name| self.names.get(name));
        let [Some(closed), Some(by_types)] = names else {
            return Ok(());
        };
        if !self
            .found
            .iter()
            .any(|[_, p, o]| [*p, *o] == [closed, by_types])
        {
            return Ok(());
        }
        let target = self.names.get(v::TARGET_CLASS);
        let targets = self.found.iter().filter(|[_, p, _]| Some(*p) == target);
        // bounded: by the statements that are found.
        let mut classes: BTreeSet<_> = targets.map(|[.., class]| *class).collect();
        classes.extend(&self.shapes);
        let below = self.with_subclasses(classes).await?;
        let kinds = self.classes(&[v::CLASS, v::SHAPE_CLASS]).await?;
        self.typed(&kinds, |_, class| below.contains(&class)).await
    }
    /// Whether anything that was found is about rules.
    async fn has_rules(&mut self) -> Result<bool, InputShapesError> {
        let rule = self.names.get(v::RULE);
        if rule.is_some_and(|rule| self.found.iter().any(|[_, p, _]| *p == rule)) {
            return Ok(true);
        }
        let Some(rdf_type) = self.names.get(v::TYPE) else {
            return Ok(false);
        };
        let kinds = self.classes(&Names::RULE_KINDS).await?;
        let mut found = self.found.iter();
        Ok(found.any(|[_, p, class]| *p == rdf_type && kinds.contains(class)))
    }
    /// Whether shapes calculate something with node expressions.
    fn calculates(&self) -> bool {
        let names = v::DERIVED.map(|name| self.names.get(name));
        let others = Names::CAN_CALCULATE.map(|name| self.names.get(name));
        let mut found = self.found.iter();
        found.any(|[_, p, o]| {
            let is_blank = || Id::from_number(*o).class() == TermClass::Blank;
            names.contains(&Some(*p)) || others.contains(&Some(*p)) && is_blank()
        })
    }
    /// Whether shapes have constraints that are queries, or somebody declares such ones.
    async fn has_queries(&mut self) -> Result<bool, InputShapesError> {
        let [query, rdf_type] = [v::SPARQL, v::TYPE].map(|name| self.names.get(name));
        let components = self.classes(&[v::COMPONENT]).await?;
        let mut found = self.found.iter();
        Ok(found
            .any(|[_, p, o]| Some(*p) == query || Some(*p) == rdf_type && components.contains(o)))
    }
    /// Take what rules and queries need and what is not about them: prefixes, the rule sets that
    /// somebody asks for, and the values of parameters.
    async fn declarations(&mut self) -> Result<(), InputShapesError> {
        for name in Names::DECLARATIONS {
            if let Some(predicate) = self.names.get(name) {
                self.statements(predicate, None, |_, _| true).await?;
            }
        }
        let declaring = self.classes(&v::DECLARING).await?;
        self.typed(&declaring, |_, _| true).await?;
        let [Some(parameter), Some(path)] =
            [v::PARAMETER, v::PATH].map(|name| self.names.get(name))
        else {
            return Ok(());
        };
        // bounded: by the statements that are found, as are the other two.
        let with = |predicate| self.found.iter().filter(move |[_, p, _]| *p == predicate);
        let parameters: HashSet<_> = with(parameter).map(|[.., object]| *object).collect();
        let paths = with(path).filter(|[subject, ..]| parameters.contains(subject));
        let properties: BTreeSet<_> = paths.map(|[.., property]| *property).collect();
        // Those that others refer to are shapes too.
        let named = self.found.iter().map(|[.., object]| *object);
        let known: HashSet<_> = self.shapes.iter().copied().chain(named).collect();
        for property in &properties {
            let is_known = |_: &Self, subject| known.contains(&subject);
            self.statements(*property, None, is_known).await?;
        }
        self.arguments_in_named_graphs(&properties, &known).await
    }
    /// Take what the named graphs say about `known` shapes and rules with these properties.
    pub(super) async fn arguments_in_named_graphs(
        &mut self,
        properties: &BTreeSet<u64>,
        known: &HashSet<u64>,
    ) -> Result<(), InputShapesError> {
        let Some(mut rows) = self.quads.as_ref().map(ColumnRun::cursor) else {
            return Ok(());
        };
        let mut next = [0; 4];
        while let Some(rows) = rows.seek(&next).await? {
            let [graph, predicate, ..] = rows[0];
            next = match properties.range(predicate..).next() {
                None => [graph + 1, 0, 0, 0],
                Some(property) if *property > predicate => [graph, *property, 0, 0],
                Some(_) => {
                    let same = |row: &&QuadRow| row[..2] == [graph, predicate];
                    for [_, p, o, s] in rows.iter().take_while(same) {
                        if known.contains(s) {
                            self.take([*s, *p, *o])?;
                        }
                        next = [graph, *p, *o, *s + 1];
                    }
                    next
                }
            };
        }
        Ok(())
    }
    /// These classes and all below them, with the statements that say so.
    pub(super) async fn classes(
        &mut self,
        first: &[&str],
    ) -> Result<BTreeSet<u64>, InputShapesError> {
        let first = first.iter().filter_map(|name| self.names.get(name));
        let first = first.collect();
        self.with_subclasses(first).await
    }
    async fn with_subclasses(
        &mut self,
        mut open: BTreeSet<u64>,
    ) -> Result<BTreeSet<u64>, InputShapesError> {
        // bounded: by the statements that are found.
        let mut all = BTreeSet::new();
        while let Some(class) = open.pop_first() {
            if !all.insert(class) {
                continue;
            }
            let Some(below) = self.names.get(v::SUBCLASS) else {
                continue;
            };
            open.extend(self.statements(below, Some(class), |_, _| true).await?);
        }
        Ok(all)
    }
    pub(super) async fn typed(
        &mut self,
        classes: &BTreeSet<u64>,
        is_wanted: impl Fn(&Self, u64) -> bool,
    ) -> Result<(), InputShapesError> {
        if let Some(rdf_type) = self.names.get(v::TYPE) {
            for class in classes {
                self.statements(rdf_type, Some(*class), &is_wanted).await?;
            }
        }
        Ok(())
    }
    /// Take the statements with a predicate, and with an object if one is given, whose
    /// subject is wanted. Returns these subjects.
    pub(super) async fn statements(
        &mut self,
        predicate: u64,
        object: Option<u64>,
        is_wanted: impl Fn(&Self, u64) -> bool,
    ) -> Result<Vec<u64>, InputShapesError> {
        // bounded: by the statements that are found.
        let mut subjects = Vec::new();
        let range = match object {
            Some(object) => KeyRange::prefix(&[predicate, object]),
            None => KeyRange::prefix(&[predicate]),
        };
        for place in 0..self.runs.len() {
            let mut rows = self.runs[place].keys.range(range);
            while let Some(rows) = rows.next().await? {
                for [p, o, s] in rows.iter().map(|key| key.fields()) {
                    if is_wanted(self, s) {
                        self.take([s, p, o])?;
                        subjects.push(s);
                    }
                }
            }
        }
        Ok(subjects)
    }
    pub(super) fn take(&mut self, statement: [u64; 3]) -> Result<(), GraphTooLarge> {
        self.found.insert(statement);
        if self.found.len() > ShapesGraph::MOST {
            return Err(GraphTooLarge);
        }
        Ok(())
    }
    /// Take the cells of the lists that parameters and expressions have, and of lists in these.
    async fn lists(&mut self, predicates: &Predicates) -> Result<(), InputShapesError> {
        let [Some(first), Some(rest)] = [v::FIRST, v::REST].map(|name| self.names.get(name)) else {
            return Ok(());
        };
        let mut takes_list = predicates.expressing.clone();
        takes_list.extend(self.names.with_lists());
        let heads = self.found.iter().filter(|[_, p, _]| takes_list.contains(p));
        let heads = heads.map(|[.., object]| *object);
        // bounded: by the statements that are found.
        let open: BTreeSet<_> = heads
            .filter(|head| !Id::from_number(*head).class().is_literal())
            .collect();
        let is_next = |predicate, value: u64| {
            predicate == rest || Id::from_number(value).class() == TermClass::Blank
        };
        self.follow(open, &[first, rest], is_next).await
    }
    /// Take the classes above the shapes of conditions, which a node has to conform to as well.
    async fn superclasses(&mut self) -> Result<(), InputShapesError> {
        let names = [v::CONDITION, v::SUBCLASS].map(|name| self.names.get(name));
        let [Some(condition), Some(below)] = names else {
            return Ok(());
        };
        let conditions = self.found.iter().filter(|[_, p, _]| *p == condition);
        // bounded: by the statements that are found.
        let shapes: BTreeSet<_> = conditions.map(|[.., shape]| *shape).collect();
        self.follow(shapes, &[below], |_, _| true).await
    }
    /// Take what nodes have for some predicates, and then the same for the values that come next.
    pub(super) async fn follow(
        &mut self,
        mut open: BTreeSet<u64>,
        predicates: &[u64],
        is_next: impl Fn(u64, u64) -> bool,
    ) -> Result<(), InputShapesError> {
        // bounded: by the statements that are found.
        let mut seen = HashSet::new();
        // bounded: one for each predicate.
        let mut all = Vec::with_capacity(predicates.len());
        for predicate in predicates {
            let joined = Joined::open(self.env, &self.runs, Order::Pso, *predicate);
            all.push((joined.await?, *predicate));
        }
        let mut values = Vec::new();
        // Each round goes one step further from all nodes.
        while !open.is_empty() {
            let mut next = BTreeSet::new();
            for (joined, predicate) in &mut all {
                joined.restart();
                for node in &open {
                    joined.find(*node);
                    while joined.next(&mut values).await? {
                        for value in &values {
                            self.take([*node, *predicate, *value])?;
                            if is_next(*predicate, *value) {
                                next.insert(*value);
                            }
                        }
                    }
                }
            }
            seen.extend(open);
            next.retain(|node| !seen.contains(node));
            open = next;
        }
        Ok(())
    }
    /// The statements with their terms.
    pub(super) async fn graph(&self, handle: &Handle) -> Result<ShapesGraph, InputShapesError> {
        let ids: BTreeSet<_> = self.found.iter().flatten().copied().collect();
        // bounded: by the statements.
        let ids: Vec<_> = ids.into_iter().map(Id::from_number).collect();
        let mut terms = HashMap::with_capacity(ids.len());
        let mut reader = TextReader::new(handle.0.lexicon.texts());
        let syntax = TermSyntax::new();
        for ids in ids.chunks(self.env.budget.texts()) {
            reader.fetch(ids.iter().copied()).await?;
            for id in ids {
                terms.insert(id.number(), syntax.owned(reader.get(*id).await?)?);
            }
        }
        let mut graph = ShapesGraph::default();
        for [s, p, o] in &self.found {
            // Every predicate is an IRI.
            if let Term::Iri(predicate) = &terms[p] {
                graph.insert(terms[s].clone(), predicate.clone(), terms[o].clone())?;
            }
        }
        for node in &self.described {
            graph.describe(terms[node].clone());
        }
        Ok(graph)
    }
}
