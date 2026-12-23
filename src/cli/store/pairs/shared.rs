//! Finds what two members of one list have in common.
use super::{Axioms, Env, Id, OwlPairRule, Row, Rows, io, rule};
use crate::reasoning::{
    Evidence, Inference, PairName, PairNames, Premises, RoundStep, RuleReference,
};
use sort_governor::ColumnCursor;

/// Hands out the contradictions, in the order of the lists and of what is in them.
pub(in crate::cli) struct Shared {
    names: PairNames<Id>,
    rows: ColumnCursor<Row, 6, Env>,
    axioms: ColumnCursor<[u64; 3], 3, Env>,
    last: Option<Row>,
    matches: u64,
}
impl Shared {
    pub(super) fn new(names: PairNames<Id>, rows: &Rows, axioms: &Axioms, matches: u64) -> Self {
        Self {
            names,
            rows: rows.cursor(),
            axioms: axioms.cursor(),
            last: None,
            matches,
        }
    }
    pub async fn next(&mut self) -> io::Result<RoundStep<Id>> {
        loop {
            let Some(rows) = self.rows.fill().await? else {
                return Ok(RoundStep::Done {
                    matches: self.matches,
                });
            };
            let mut found = None;
            let mut read = 0;
            for row in rows {
                read += 1;
                found = Self::contradiction(&mut self.last, *row);
                if found.is_some() {
                    break;
                }
            }
            self.rows.consume(read);
            if let Some(pair) = found {
                return Ok(RoundStep::Review(self.inference(pair).await?));
            }
        }
    }
    /// The row before and this one, if they are about two members of one list that
    /// exclude each other.
    fn contradiction(last: &mut Option<Row>, row: Row) -> Option<[Row; 2]> {
        let different = OwlPairRule::DIFFERENT.contains(&rule(row[0]));
        let same = if different { 3 } else { 4 };
        let known = last.filter(|last| last[..same] == row[..same]);
        if !different {
            *last = Some(row);
            return known.map(|known| [known, row]);
        }
        // The first row about a term is that of its first place in the list, if it is a
        // member. The others are about members that it is equal to.
        match known {
            None => {
                *last = Some(row);
                None
            }
            Some(known) => {
                (known[3] == 0 && row[3] == 1 && known[4] < row[4]).then_some([known, row])
            }
        }
    }
    async fn inference(&mut self, [first, second]: [Row; 2]) -> io::Result<Inference<Id>> {
        let [number, head, ..] = first;
        let rule = rule(number);
        let axioms = self.axioms.seek(&[number, head, 0]).await?;
        let node = match axioms {
            Some([[.., node], ..]) => Id::from_number(*node),
            _ => return Err(io::Error::other("a list without an owner")),
        };
        let [rdf_type, same_as] = [PairName::Type, PairName::SameAs].map(|name| self.names[name]);
        let [class, property] = rule.axiom().map(|name| self.names[name]);
        let fact = |[_, _, s, o, _, member]: Row| {
            let [s, member] = [s, member].map(Id::from_number);
            match rule {
                OwlPairRule::PrpAdp => [s, member, Id::from_number(o)],
                OwlPairRule::CaxAdc => [s, rdf_type, member],
                OwlPairRule::EqDiff2 | OwlPairRule::EqDiff3 => [s, same_as, member],
            }
        };
        let mut premises = vec![
            [node, rdf_type, class],
            [node, property, Id::from_number(head)],
        ];
        if !OwlPairRule::DIFFERENT.contains(&rule) {
            premises.push(fact(first));
        }
        premises.push(fact(second));
        Ok(Inference {
            triple: premises[2],
            evidence: Evidence::Rule {
                rule: RuleReference::List(rule.clause()),
                premises: Premises::new(premises),
            },
        })
    }
}
