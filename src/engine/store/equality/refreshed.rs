//! Pairs of literals with one value in a graph, also after rules have calculated new ones.
use super::{
    super::{Handle, graph::Graph, relation::View},
    Classes, Pairs, Spelled, Spellings,
};
use std::{io, sync::Arc};

impl Handle {
    /// Compare the literals that were added since the last time.
    pub(super) async fn refresh_values(&self) -> io::Result<Option<Arc<Spelled>>> {
        let Some(known) = self.spelled() else {
            return Ok(None);
        };
        let makes_terms = self.0.named.get().is_some_and(|named| named.made.terms);
        if !makes_terms || known.end == self.0.lexicon.next().await {
            return Ok(Some(known));
        }
        let found = Arc::new(Spellings::new(self).find_after(Some(&known)).await?);
        self.keep_values(found.clone());
        Ok(Some(found))
    }
}
impl Graph {
    /// Pairs of literals with one value, unless the last call had them.
    pub(super) async fn equal_values(&mut self, view: &View) -> io::Result<Pairs> {
        let spelled = self.handle.refresh_values().await?;
        let end = spelled.as_ref().map_or(0, |spelled| spelled.end);
        let classes = self.classes_mut();
        let begins = classes.is_some_and(|classes| classes.begin_values(end));
        let shared = &self.handle.0;
        let Some(spelled) = spelled.filter(|_| begins) else {
            return Ok(shared.env.sort_few().finish().await?);
        };
        let asked = self.classes().map(Classes::asked).cloned();
        let named = shared.named.get().zip(asked);
        if let Some((named, asked)) = &named {
            named.keep_asked(asked.clone());
        }
        let pairs = spelled.within(&shared.env, view, named).await?;
        match self.classes() {
            Some(classes) => classes.represented(&shared.env, pairs).await,
            None => Ok(pairs),
        }
    }
}
