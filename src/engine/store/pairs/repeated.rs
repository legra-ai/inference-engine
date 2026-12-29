//! Finds what is in a list of different terms twice, where the run does not look for it.
//!
//! A term equals itself, and a literal equals another one with its value. A run that cannot
//! make two terms equal states neither, as only such a list can tell. So the members of the
//! lists are compared here, and the rest of the graph is not read for it.
use super::{
    super::{Env, equality::Values},
    Arc, Id, OwlPairRule, Session, io, rule,
};
use crate::engine::id::TermClass;
use sort_governor::ColumnSession;

/// A rule, the first cell of a list, the hash of a value, the place in the list, and the
/// literal.
type Hashed = [u64; 5];

/// Whether a term is a literal that can have the value of another one.
fn is_literal(term: u64) -> bool {
    matches!(Id::from_number(term).class(), TermClass::Literal(Some(_)))
}

/// What a run does not state itself about equal terms.
pub(super) struct Repeated {
    /// That each term equals itself.
    pub itself: bool,
    /// The literals with one value.
    pub values: Option<Values>,
}
/// The members of lists that can be equal to another one.
pub(super) struct Members {
    of: Repeated,
    hashed: ColumnSession<Hashed, 5, Env>,
}
impl Members {
    pub fn new(of: Repeated, env: &Arc<Env>) -> Self {
        Self {
            of,
            hashed: env.sort_few(),
        }
    }
    /// Read the literals of a block of members together, before they are added.
    pub async fn expect(&mut self, rows: &[[u64; 4]]) -> io::Result<()> {
        let Some(values) = &mut self.of.values else {
            return Ok(());
        };
        let different = rows
            .iter()
            .filter(|[number, ..]| OwlPairRule::DIFFERENT.contains(&rule(*number)));
        let literals = different.map(|[_, member, ..]| *member);
        values
            .expect(literals.filter(|term| is_literal(*term)))
            .await
    }
    /// Take a rule, a member, the first cell of its list and its place there.
    pub async fn add(
        &mut self,
        [number, member, head, place]: [u64; 4],
        all: &mut Session,
    ) -> io::Result<()> {
        if self.of.itself {
            all.extend(&[[number, head, member, 1, place, member]])
                .await?;
        }
        if let Some(values) = self.of.values.as_mut().filter(|_| is_literal(member))
            && let Some(hash) = values.hash(member).await?
        {
            self.hashed
                .extend(&[[number, head, hash, place, member]])
                .await?;
        }
        Ok(())
    }
    /// Add the literals with the value of an earlier one of the same list.
    pub async fn finish(self, all: &mut Session) -> io::Result<()> {
        let Some(mut values) = self.of.values else {
            return Ok(());
        };
        let hashed = self.hashed.finish().await?;
        let mut last = None;
        // bounded: the different values with one hash.
        let mut first: Vec<u64> = Vec::new();
        let mut rows = hashed.cursor();
        while let Some(rows) = rows.next().await? {
            for [number, head, hash, place, member] in rows {
                if last.replace([*number, *head, *hash]) != Some([*number, *head, *hash]) {
                    first.clear();
                }
                let mut equal = None;
                for known in &first {
                    if known == member || values.agree(*known, *member).await? {
                        equal = Some(*known);
                        break;
                    }
                }
                match equal {
                    None => first.push(*member),
                    Some(known) => {
                        all.extend(&[[*number, *head, known, 1, *place, *member]])
                            .await?;
                    }
                }
            }
        }
        Ok(())
    }
}
