//! The datatypes of a value that literals of several datatypes write.
use super::{
    super::{
        Env,
        key::{Key, Order},
        lexicon::Lexicon,
        literals::Typing,
        relation::View,
        run::{KeySession, Keys},
    },
    Pairs, Spelled,
};
use crate::engine::id::Id;
use rdf_reasoning::NumericIdentityPolicy;
use std::{io, sync::Arc};

impl Spelled {
    /// Each literal of a graph in the datatypes of all literals there with its value.
    ///
    /// By the policy `exact-number` the integer 1 and the double 1 are one value, which is
    /// in the datatypes of both. No literal is then outside a datatype because the other
    /// one represents it. By the other policies equal literals have the same datatypes
    /// already, and there are no rows.
    pub async fn typings(
        &self,
        env: &Arc<Env>,
        lexicon: &Lexicon,
        view: &View,
        typing: &Typing,
    ) -> io::Result<Keys> {
        let mut typings: KeySession = env.sort_few();
        if lexicon.identity().policy != NumericIdentityPolicy::ExactNumber || self.is_empty() {
            return Ok(typings.finish().await?);
        }
        let literals = self.of_graph(env, view).await?;
        let datatypes = Self::datatypes(env, lexicon, &literals).await?;
        let classes = typing.bits();
        let mut datatypes = datatypes.cursor();
        let mut last = [0; 2];
        let mut rows = literals.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: the mapped datatypes for each row of one block.
            let mut found = Vec::new();
            for [value, literal] in rows {
                if last[0] != *value {
                    last = [*value, 0];
                    while let Some(rows) = datatypes.fill().await? {
                        let [known, bits] = rows[0];
                        if known > *value {
                            break;
                        }
                        last[1] |= if known == *value { bits } else { 0 };
                        datatypes.consume(1);
                    }
                }
                let of = classes.iter().filter(|(bit, _)| last[1] & bit != 0);
                found.extend(of.map(|(_, class)| {
                    let triple = [Id::from_number(*literal), typing.rdf_type, *class];
                    Key::new(Order::Pos, triple)
                }));
            }
            typings.extend(&found).await?;
        }
        Ok(typings.finish().await?)
    }
    /// The value of each literal, and the datatypes of that literal.
    async fn datatypes(env: &Arc<Env>, lexicon: &Lexicon, literals: &Pairs) -> io::Result<Pairs> {
        let mut by_literal = env.sort();
        let mut rows = literals.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let rows: Vec<_> = rows
                .iter()
                .map(|[value, literal]| [*literal, *value])
                .collect();
            by_literal.extend(&rows).await?;
        }
        let by_literal = by_literal.finish().await?;
        let mut datatypes = env.sort();
        let Some(members) = lexicon.members().await? else {
            return Ok(datatypes.finish().await?);
        };
        let mut members = members.cursor();
        let mut rows = by_literal.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut found = Vec::new();
            for [literal, value] in rows {
                if let Some([[known, bits], ..]) = members.seek(&[*literal, 0]).await?
                    && known == literal
                {
                    found.push([*value, *bits]);
                }
            }
            datatypes.extend(&found).await?;
        }
        Ok(datatypes.finish().await?)
    }
}
