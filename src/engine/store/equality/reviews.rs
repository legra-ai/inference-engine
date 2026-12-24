//! Changed facts that the caller decides about.
use super::super::{
    Env,
    key::KeyRange,
    run::{KeySession, Keys},
};
use crate::{engine::id::Id, reasoning::Review};
use std::{io, sync::Arc};

impl Review<Id> {
    /// Whether the caller decides about a row.
    pub(in crate::engine::store) fn has(&self, [s, p, o]: &[Id; 3]) -> bool {
        let class = |term: &Id| self.classes.iter().find(|(class, _)| class == term);
        if *p == self.subclass {
            return class(o).is_some() && class(s).is_some();
        }
        if *p != self.rdf_type {
            return false;
        }
        let Some((_, certain)) = class(o) else {
            return false;
        };
        match s.class().datatype() {
            Some(datatype) => self.map.contains(datatype) && !certain.contains(datatype),
            None => class(s).is_some(),
        }
    }
    /// Whether the caller decides about some row that puts a term in this class.
    pub(in crate::engine::store) fn has_class(&self, class: Id) -> bool {
        self.classes.iter().any(|(known, _)| *known == class)
    }
    /// The rows of a run that the caller decides about.
    pub(super) async fn of(&self, env: &Arc<Env>, keys: &Keys) -> io::Result<Keys> {
        let mut found: KeySession = env.sort_few();
        for (class, _) in self.classes.iter() {
            for predicate in [self.rdf_type, self.subclass] {
                let range = KeyRange::prefix(&[predicate.number(), class.number()]);
                let mut rows = keys.range(range);
                while let Some(rows) = rows.next().await? {
                    let order = super::super::key::Order::Pos;
                    let rows = rows.iter().filter(|key| self.has(&key.triple(order)));
                    // bounded: one block of rows.
                    found.extend(&rows.copied().collect::<Vec<_>>()).await?;
                }
            }
        }
        Ok(found.finish().await?)
    }
}
