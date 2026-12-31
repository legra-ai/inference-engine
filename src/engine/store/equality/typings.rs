//! The datatypes of a value that literals of several datatypes write.
use super::{
    super::{
        Env,
        key::{Key, Order},
        lexicon::Lexicon,
        literals::Typing,
        relation::View,
        run::{KeySession, Keys},
        service::Handle,
    },
    Pairs, Spelled,
    values::Values,
};
use crate::engine::{datatypes::Mentions, id::Id};
use rdf_reasoning::{NumericIdentityPolicy, RdfMappedDatatypeSet};
use std::{io, sync::Arc};

impl Handle {
    /// The datatypes that contain the value of a literal: those of [`Spelled::typings`] too.
    pub async fn datatypes_of_value(&self, literal: Id) -> io::Result<RdfMappedDatatypeSet> {
        let lexicon = &self.0.lexicon;
        let Some(members) = lexicon.members().await? else {
            return Ok(RdfMappedDatatypeSet::EMPTY);
        };
        let of = async |literal: u64| -> io::Result<u64> {
            let mut row = members.range([literal, 0]..=[literal, u64::MAX]);
            Ok(row.fill().await?.map_or(0, |rows| rows[0][1]))
        };
        let mut bits = of(literal.number()).await?;
        if lexicon.identity().policy == NumericIdentityPolicy::ExactNumber
            && let Some(spelled) = self.spelled()
            && let Some(first) = spelled.first(literal.number()).await?
            && let Some(hash) = Values::new(lexicon).hash(first).await?
        {
            let mut rows = spelled.hashed.range([hash, 0]..=[hash, u64::MAX]);
            while let Some(rows) = rows.next().await? {
                for [_, other] in rows {
                    if spelled.first(*other).await? == Some(first) {
                        bits |= of(*other).await?;
                    }
                }
            }
        }
        Ok(Mentions::from_bits(bits).0)
    }
}
impl Spelled {
    /// The first of the literals with the value of this one, if it is not the only one.
    pub(super) async fn first(&self, literal: u64) -> io::Result<Option<u64>> {
        let mut row = self.literals.range([literal, 0]..=[literal, u64::MAX]);
        Ok(row.fill().await?.map(|rows| rows[0][1]))
    }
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
