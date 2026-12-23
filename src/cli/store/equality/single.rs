//! Values that are equal because a restriction allows at most one.
//!
//! These are the rules `cls-maxc2`, `cls-maxqc3` and `cls-maxqc4`.
use super::{
    super::{Env, Handle, key::Order, tasks::Tasks},
    EdgeRow,
    candidates::{Candidates, EdgeSession},
    facts::{Members, Membership, Values},
};
use crate::{
    cli::id::{Id, TermClass},
    reasoning::{Cardinality, SingleName, TripleCursor, TripleSource},
};
use oxrdf::Term;
use rdf_reasoning::RdfMappedDatatype;
use sort_governor::ColumnSession;
use std::{io, str::FromStr, sync::Arc};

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
    facts: &'a Arc<Candidates>,
    /// Whether a restriction is new. It is about facts of any age.
    new: bool,
    // bounded: `RESTRICTIONS`.
    waiting: Vec<Restriction>,
    found: Comparable,
}
/// The values of members with several.
struct Comparable {
    /// Property, class of the value or 0, member and value.
    comparable: Columns,
    /// Class of the value, value, property and member.
    qualified: Columns,
}
impl<'a> Singles<'a> {
    /// Restrictions that are read together.
    const RESTRICTIONS: usize = 1024;

    pub fn new(facts: &'a Arc<Candidates>) -> Self {
        let names = &facts.vocabulary.single;
        let schema = [
            SingleName::MaxCardinality,
            SingleName::MaxQualifiedCardinality,
            SingleName::OnProperty,
            SingleName::OnClass,
        ];
        Self {
            facts,
            new: schema.iter().any(|name| facts.may_add(&[names[*name]])),
            waiting: Vec::new(),
            found: Comparable {
                comparable: facts.env().sort(),
                qualified: facts.env().sort(),
            },
        }
    }
    /// A pair for each further value with the smallest one, and whether there is any.
    pub async fn find(mut self, edges: &mut EdgeSession) -> io::Result<bool> {
        let names = &self.facts.vocabulary.single;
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
                    self.restrict(class, qualified).await?;
                }
            }
        }
        self.collect().await?;
        self.found.keep_members(self.facts).await?;
        self.found.compare(edges).await
    }
    /// Collect for every property, and class of values, that a restriction names.
    async fn restrict(&mut self, class: Id, qualified: bool) -> io::Result<()> {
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
                self.add(restriction).await?;
                continue;
            }
            let mut classes = self.facts.scan(on_class).await?;
            while let Some([_, _, of]) = classes.next().await? {
                restriction.of = Some(of).filter(|of| *of != names[SingleName::Thing]);
                self.add(restriction).await?;
            }
        }
        Ok(())
    }
    async fn add(&mut self, restriction: Restriction) -> io::Result<()> {
        self.waiting.push(restriction);
        if self.waiting.len() == Self::RESTRICTIONS {
            self.collect().await?;
        }
        Ok(())
    }
    /// Look at the restrictions that wait, some at a time.
    async fn collect(&mut self) -> io::Result<()> {
        let empty = self.found.fork();
        let search = |restriction: Restriction| {
            restriction.search(self.facts.clone(), self.new, empty.fork())
        };
        let workers = self.facts.env().budget.workers();
        let waiting = std::mem::take(&mut self.waiting);
        let mut tasks = Tasks::new(workers, waiting.into_iter(), search);
        while let Some(part) = tasks.next().await? {
            self.found.join(part).await?;
        }
        Ok(())
    }
}
impl Restriction {
    /// Collect the values of members with several, if something about them was added.
    async fn search(
        self,
        facts: Arc<Candidates>,
        new: bool,
        mut into: Comparable,
    ) -> io::Result<Comparable> {
        let Self {
            class,
            property,
            of,
        } = self;
        let rdf_type = facts.vocabulary.rdf_type;
        // A value that is in the class now can be one of any member.
        let all = new || of.is_some_and(|of| facts.may_add(&[rdf_type, of]));
        if !(all || facts.may_add(&[property]) || facts.may_add(&[rdf_type, class])) {
            return Ok(into);
        }
        let mut members = if all {
            Members::all(&facts, class)
        } else {
            Members::changed(&facts, class, &[property])
        };
        let mut values = Values::open(&facts, property, Order::Pso).await?;
        // bounded: one block of rows each.
        let (mut some, mut found) = (Vec::new(), Vec::new());
        while members.next(&mut some).await? {
            for member in &some {
                values.turn_to(*member);
                // Nothing is equal to a value that is alone, so the first one waits.
                let mut waiting = None;
                while values.next(&mut found).await? {
                    if waiting.is_none() && found.len() == 1 {
                        waiting = found.pop();
                        continue;
                    }
                    found.extend(waiting.replace(found[0]));
                    let rows = found.iter().map(|value| self.row(*member, *value));
                    // bounded: one block of rows.
                    let rows: Vec<_> = rows.collect();
                    let session = if of.is_some() {
                        &mut into.qualified
                    } else {
                        &mut into.comparable
                    };
                    session.extend(&rows).await?;
                }
            }
        }
        into.comparable.flush().await?;
        into.qualified.flush().await?;
        Ok(into)
    }
    fn row(self, member: u64, value: u64) -> [u64; 4] {
        let property = self.property.number();
        match self.of {
            Some(of) => [of.number(), value, property, member],
            None => [property, 0, member, value],
        }
    }
}
impl Comparable {
    /// An empty one that a task can fill.
    fn fork(&self) -> Self {
        Self {
            comparable: self.comparable.fork().with_workers(1),
            qualified: self.qualified.fork().with_workers(1),
        }
    }
    async fn join(&mut self, part: Self) -> io::Result<()> {
        self.comparable.join(part.comparable).await?;
        self.qualified.join(part.qualified).await?;
        Ok(())
    }
    /// Pass on the values that are in the class of their restriction.
    async fn keep_members(&mut self, facts: &Candidates) -> io::Result<()> {
        let empty = facts.env().sort_few();
        let qualified = std::mem::replace(&mut self.qualified, empty);
        let qualified = qualified.finish().await?;
        let mut membership = Membership::new(facts);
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
