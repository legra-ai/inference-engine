//! Finds out whether the input says anything about the shapes that others refer to.
use super::{InputShapesError, search::Search};
use crate::{
    engine::id::{Id, TermClass},
    shacl::vocabulary as v,
};
use sort_governor::ColumnRun;
use std::collections::HashSet;

impl Search<'_> {
    /// Look at all statements, but only if a shape has no statement that is about shapes.
    pub(super) async fn look_for_undescribed(&mut self) -> Result<(), InputShapesError> {
        if self.without_statements(&[]).is_empty() {
            return Ok(());
        }
        // The shape can be in an ontology that is not here.
        let imports = self.names.get(v::IMPORTS);
        if let Some(imports) = imports {
            self.statements(imports, None, |_, _| true).await?;
        }
        let mut open = self.without_statements(imports.as_slice());
        for run in &self.runs {
            let mut rows = run.keys.cursor();
            while let Some(rows) = rows.next().await? {
                for [.., subject] in rows.iter().map(|key| key.fields()) {
                    if open.remove(&subject) {
                        self.described.push(subject);
                    }
                }
            }
        }
        if let Some(mut rows) = self.quads.as_ref().map(ColumnRun::cursor) {
            while let Some(rows) = rows.next().await? {
                for [.., subject] in rows {
                    if open.remove(subject) {
                        self.described.push(*subject);
                    }
                }
            }
        }
        Ok(())
    }
    /// The IRIs that shapes refer to as shapes, or that `others` have as values, and that no
    /// statement here is about.
    // bounded: by the statements that are found.
    fn without_statements(&self, others: &[u64]) -> HashSet<u64> {
        let ids = |names: &[&str]| -> HashSet<u64> {
            names
                .iter()
                .filter_map(|name| self.names.get(name))
                .collect()
        };
        let mut one = ids(&v::TO_SHAPE);
        one.extend(self.names.get(v::PROPERTY));
        one.extend(others);
        let several = ids(&v::TO_SHAPES);
        let mut named = HashSet::new();
        let mut open = Vec::new();
        for [_, predicate, object] in &self.found {
            if one.contains(predicate) {
                named.insert(*object);
            } else if several.contains(predicate) {
                open.push(*object);
            }
        }
        if let [Some(first), Some(rest)] = [v::FIRST, v::REST].map(|name| self.names.get(name)) {
            let mut seen = HashSet::new();
            while let Some(cell) = open.pop() {
                if !seen.insert(cell) {
                    continue;
                }
                let of = |predicate| {
                    let values = [cell, predicate, 0]..=[cell, predicate, u64::MAX];
                    self.found.range(values).map(|[.., value]| *value)
                };
                named.extend(of(first));
                open.extend(of(rest));
            }
        }
        let is_iri = |node: &u64| Id::from_number(*node).class() == TermClass::Iri;
        named.retain(|node| {
            let about = [*node, 0, 0]..=[*node, u64::MAX, u64::MAX];
            is_iri(node) && self.found.range(about).next().is_none()
        });
        named
    }
}
