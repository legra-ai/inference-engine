//! Values that are equal because a restriction allows at most one.
//!
//! These are the rules `cls-maxc2`, `cls-maxqc3` and `cls-maxqc4`.
use super::{
    super::{Env, Handle},
    EdgeRow,
    candidates::{Candidates, EdgeSession},
    facts::{Membership, Values},
};
use crate::{
    cli::id::{Id, TermClass},
    reasoning::{Cardinality, SingleName, TripleCursor, TripleSource},
};
use oxrdf::Term;
use rdf_reasoning::RdfMappedDatatype;
use sort_governor::ColumnSession;
use std::{io, str::FromStr};

impl Handle {
    /// What number a term is as the maximum of a restriction.
    pub async fn cardinality(&self, term: Id) -> io::Result<Cardinality> {
        let TermClass::Literal(Some(RdfMappedDatatype::Selected(datatype))) = term.class() else {
            return Ok(Cardinality::Other);
        };
        match Term::from_str(&self.text(term).await?).map_err(io::Error::other)? {
            Term::Literal(literal) => Ok(Cardinality::of(literal.value(), datatype)),
            _ => Err(io::Error::other("scratch literal is malformed")),
        }
    }
}

/// Columns that together tell which value of what is to be compared.
type Columns = ColumnSession<[u64; 4], 4, Env>;

/// A member of `class` has at most one value of a property, or one that is in `of`.
#[derive(Clone, Copy)]
struct Restriction {
    class: Id,
    property: Id,
    of: Option<Id>,
}
/// Collects the values that restrictions are about.
pub(super) struct Singles<'a> {
    facts: &'a Candidates,
    values: Values<'a>,
    /// Property, class of the value or 0, member and value.
    comparable: Columns,
    /// Class of the value, value, property and member.
    qualified: Columns,
}
impl<'a> Singles<'a> {
    pub fn new(facts: &'a Candidates) -> Self {
        Self {
            facts,
            values: Values::new(facts),
            comparable: facts.env().sort(),
            qualified: facts.env().sort(),
        }
    }
    /// A pair for each further value with the smallest one, and whether there is any.
    pub async fn find(mut self, edges: &mut EdgeSession) -> io::Result<bool> {
        let names = &self.facts.vocabulary.single;
        let schema = [
            SingleName::MaxCardinality,
            SingleName::MaxQualifiedCardinality,
            SingleName::OnProperty,
            SingleName::OnClass,
        ];
        // Another restriction is about facts of any age.
        let new = schema
            .iter()
            .any(|name| self.facts.may_add(&[names[*name]]));
        for (name, qualified) in [
            (SingleName::MaxCardinality, false),
            (SingleName::MaxQualifiedCardinality, true),
        ] {
            let pattern = [None, Some(names[name]), None];
            let mut restrictions = self.facts.scan(pattern).await?;
            let mut last = None;
            while let Some([class, _, literal]) = restrictions.next().await? {
                let one = match last {
                    Some((known, one)) if known == literal => one,
                    _ => self.facts.handle.cardinality(literal).await? == Cardinality::One,
                };
                last = Some((literal, one));
                if one {
                    self.restrict(class, qualified, new).await?;
                }
            }
        }
        self.keep_members().await?;
        self.compare(edges).await
    }
    /// Collect for every property, and class of values, that a restriction names.
    async fn restrict(&mut self, class: Id, qualified: bool, new: bool) -> io::Result<()> {
        let names = &self.facts.vocabulary.single;
        let on_property = [Some(class), Some(names[SingleName::OnProperty]), None];
        let on_class = [Some(class), Some(names[SingleName::OnClass]), None];
        let mut properties = self.facts.scan(on_property).await?;
        while let Some([_, _, property]) = properties.next().await? {
            let mut restriction = Restriction {
                class,
                property,
                of: None,
            };
            if !qualified {
                self.collect(restriction, new).await?;
                continue;
            }
            let mut classes = self.facts.scan(on_class).await?;
            while let Some([_, _, of]) = classes.next().await? {
                restriction.of = Some(of).filter(|of| *of != names[SingleName::Thing]);
                self.collect(restriction, new).await?;
            }
        }
        Ok(())
    }
    async fn collect(&mut self, restriction: Restriction, new: bool) -> io::Result<()> {
        let Restriction {
            class,
            property,
            of,
        } = restriction;
        let rdf_type = self.facts.vocabulary.rdf_type;
        let mut classes = [Some(class), of].into_iter().flatten();
        if !(new
            || self.facts.may_add(&[property])
            || classes.any(|class| self.facts.may_add(&[rdf_type, class])))
        {
            return Ok(());
        }
        let mut members = self.facts.members(class).await?;
        while let Some([member, ..]) = members.next().await? {
            let values = self.values.of(member, property).await?;
            let session = if of.is_some() {
                &mut self.qualified
            } else {
                &mut self.comparable
            };
            // Nothing is equal to a value that is alone, so the first one waits.
            let mut waiting = values.next().await?;
            while let Some([_, _, value]) = values.next().await? {
                for [_, _, value] in waiting
                    .take()
                    .into_iter()
                    .chain([[member, property, value]])
                {
                    let row = Self::row(restriction, member, value);
                    session.extend(&[row]).await?;
                }
            }
        }
        Ok(())
    }
    fn row(restriction: Restriction, member: Id, value: Id) -> [u64; 4] {
        let (property, member) = (restriction.property.number(), member.number());
        match restriction.of {
            Some(of) => [of.number(), value.number(), property, member],
            None => [property, 0, member, value.number()],
        }
    }
    /// Pass on the values that are in the class of their restriction.
    async fn keep_members(&mut self) -> io::Result<()> {
        let empty = self.facts.env().sort_few();
        let qualified = std::mem::replace(&mut self.qualified, empty);
        let qualified = qualified.finish().await?;
        let mut membership = Membership::new(self.facts);
        let mut last: Option<([u64; 2], bool)> = None;
        let mut rows = qualified.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut kept = Vec::with_capacity(rows.len());
            for [of, value, property, member] in rows {
                let known = match last {
                    Some((asked, known)) if asked == [*of, *value] => known,
                    _ => membership.has(*of, *value).await?,
                };
                last = Some(([*of, *value], known));
                kept.extend(known.then_some([*property, *of, *member, *value]));
            }
            self.comparable.extend(&kept).await?;
        }
        Ok(())
    }
    async fn compare(self, edges: &mut EdgeSession) -> io::Result<bool> {
        let values = self.comparable.finish().await?;
        let mut found = false;
        // The first value of the property, class and member that are being read.
        let mut least: Option<[u64; 4]> = None;
        let mut rows = values.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut pairs: Vec<EdgeRow> = Vec::new();
            for row in rows {
                let first = least.filter(|least| least[..3] == row[..3]);
                let [property, _, member, value] = *row;
                match first {
                    Some([.., first]) if first != value => {
                        pairs.push([first, value, property, value, member]);
                    }
                    Some(_) => {}
                    None => least = Some(*row),
                }
            }
            found |= !pairs.is_empty();
            edges.extend(&pairs).await?;
        }
        Ok(found)
    }
}
