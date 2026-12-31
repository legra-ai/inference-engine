//! Collects the functions that a shapes graph makes of node expressions, and their calls.
use super::{InputShapesError, named_graphs::Predicates, search::Search};
use crate::{
    engine::{
        id::{Id, TermClass},
        store::key::KeyRange,
    },
    shacl::{ShapesGraph, vocabulary as v},
};
use std::collections::{BTreeSet, HashMap, HashSet};

impl Search<'_> {
    /// A property with more statements than this is one of the data as well.
    const FEW: usize = 1024;

    /// Take what is stated about functions with a body, and the expressions that call them. The
    /// property of a call can be one of the data too, so only nodes that are expressions count.
    pub(super) async fn functions(
        &mut self,
        predicates: &Predicates,
    ) -> Result<(), InputShapesError> {
        let Some(body) = self.names.get(v::BODY) else {
            return Ok(());
        };
        // bounded: by the statements that are found, as all below.
        let functions = self.statements(body, None, |_, _| true).await?;
        let functions: HashSet<_> = functions.into_iter().collect();
        let kinds = self.classes(&[v::LIST_FUNCTION, v::NAMED_FUNCTION]).await?;
        self.typed(&kinds, |_, subject| functions.contains(&subject))
            .await?;
        let mut parameters = HashSet::new();
        if let Some(parameter) = self.names.get(v::PARAMETER) {
            let is_function = |_: &Self, subject| functions.contains(&subject);
            self.statements(parameter, None, is_function).await?;
            let declared = self.found.iter();
            let declared = declared.filter(|[s, p, _]| *p == parameter && functions.contains(s));
            parameters.extend(declared.map(|[.., object]| *object));
        }
        for name in [v::PATH, v::OPTIONAL, v::KEY_PARAMETER] {
            if let Some(predicate) = self.names.get(name) {
                let is_parameter = |_: &Self, subject| parameters.contains(&subject);
                self.statements(predicate, None, is_parameter).await?;
            }
        }
        let path = self.names.get(v::PATH);
        let paths = self.found.iter();
        let paths = paths.filter(|[s, p, _]| Some(*p) == path && parameters.contains(s));
        let paths = paths.map(|[.., path]| *path);
        let is_iri = |term: &u64| Id::from_number(*term).class() == TermClass::Iri;
        let calls: BTreeSet<_> = functions.iter().copied().chain(paths).collect();
        let calls: BTreeSet<_> = calls.into_iter().filter(is_iri).collect();
        self.calls(&calls, predicates).await
    }
    /// Take the calls in all expressions, and in what these have as arguments.
    async fn calls(
        &mut self,
        calls: &BTreeSet<u64>,
        predicates: &Predicates,
    ) -> Result<(), InputShapesError> {
        let rest = self.names.get(v::REST);
        let mut leads = &predicates.expressing | calls;
        leads.extend(
            [v::FIRST, v::REST]
                .iter()
                .filter_map(|name| self.names.get(name)),
        );
        leads.extend(self.names.with_lists());
        // All statements with the properties of SHACL and SPARQL are there already.
        let calls = calls - &predicates.expressing;
        let (few, mut followed) = self.few_statements(&calls).await?;
        followed.extend(
            [v::FIRST, v::REST]
                .iter()
                .filter_map(|name| self.names.get(name)),
        );
        loop {
            let before = self.found.len();
            // bounded: by the statements that are found, as the other one.
            let nodes = self.found.iter().filter(|[_, p, _]| leads.contains(p));
            let nodes: BTreeSet<_> = nodes
                .map(|[.., object]| *object)
                .filter(|object| Self::is_blank(*object))
                .collect();
            for node in &nodes {
                for [predicate, object] in few.get(node).into_iter().flatten() {
                    self.take([*node, *predicate, *object])?;
                }
            }
            let known = nodes.iter().copied().collect();
            self.follow(nodes, &followed, |predicate, value| {
                Some(predicate) == rest || Self::is_blank(value)
            })
            .await?;
            if !calls.is_empty() {
                self.arguments_in_named_graphs(&calls, &known).await?;
            }
            // What a call has as an argument can be a call again.
            if self.found.len() == before {
                return Ok(());
            }
        }
    }
    fn is_blank(term: u64) -> bool {
        Id::from_number(term).class() == TermClass::Blank
    }
    /// The statements about blank nodes with these properties, by their subjects. Most functions
    /// have only their calls. The properties that the data has more often are apart.
    async fn few_statements(
        &self,
        predicates: &BTreeSet<u64>,
    ) -> Result<(HashMap<u64, Vec<[u64; 2]>>, Vec<u64>), InputShapesError> {
        // bounded: `Self::FEW` for each function, and `ShapesGraph::MOST` for all.
        let mut few: HashMap<u64, Vec<[u64; 2]>> = HashMap::new();
        let mut count = 0;
        let mut many = Vec::new();
        'predicates: for predicate in predicates {
            // bounded: `Self::FEW` and one block of rows.
            let mut own = Vec::new();
            for run in &self.runs {
                let mut rows = run.keys.range(KeyRange::prefix(&[*predicate]));
                while let Some(rows) = rows.next().await? {
                    let rows = rows.iter().map(|key| key.fields());
                    own.extend(rows.filter(|[.., subject]| Self::is_blank(*subject)));
                    if own.len() > Self::FEW || count + own.len() > ShapesGraph::MOST {
                        many.push(*predicate);
                        continue 'predicates;
                    }
                }
            }
            count += own.len();
            for [_, object, subject] in own {
                few.entry(subject).or_default().push([*predicate, object]);
            }
        }
        Ok((few, many))
    }
    /// Without an expression that could call a function, only what is no function counts: a shape
    /// that has a body by mistake.
    pub(super) async fn bodies_of_shapes(&mut self) -> Result<(), InputShapesError> {
        let Some(body) = self.names.get(v::BODY) else {
            return Ok(());
        };
        // bounded: by the statements that are found.
        let mut functions = HashSet::new();
        if let Some(rdf_type) = self.names.get(v::TYPE) {
            for kind in self.classes(&[v::LIST_FUNCTION, v::NAMED_FUNCTION]).await? {
                functions.extend(self.statements(rdf_type, Some(kind), |_, _| true).await?);
            }
        }
        let is_wrong =
            |search: &Self, node| search.shapes.contains(&node) && !functions.contains(&node);
        self.statements(body, None, is_wrong).await?;
        Ok(())
    }
}
