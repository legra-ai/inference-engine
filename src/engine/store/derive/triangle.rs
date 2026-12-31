//! Rules that compare two facts about the same thing by a statement of the schema.
use super::{
    super::{Env, key::Order, run::Keys},
    join::{Join, Role},
    presence::{Runs, Sources},
    rule::Step,
    table::Table,
};
use crate::{
    engine::id::Id,
    reasoning::program::{Atom, Rule, Slot},
};
use std::{
    collections::{HashMap, HashSet},
    io,
    sync::Arc,
};

/// Three premises of which each two have a variable in common that the third has not,
/// such as `A disjointWith B`, `x type A` and `x type B`.
///
/// Read from the schema, each pair `A, B` takes all rows of `A`. A hundred classes that
/// are disjoint with each other take each fact about a member 99 times. Read from the
/// facts, a row `x type A` needs the other types of `x` or the classes that are disjoint
/// with `A`, whichever are fewer. In the order of `x` those are next to each other, and
/// most members have one type that the schema says anything about.
pub(super) struct Triangle {
    /// The premise with the fewest rows, for the schema.
    schema: usize,
    /// The premises for the facts, in the order in which a join from the schema has them.
    facts: [usize; 2],
}
impl Triangle {
    /// How often a join may read a fact on average before it is wide.
    const OFTEN: u64 = 8;

    /// The triangle of a join that starts with the schema.
    pub fn of(join: &Join) -> Option<Self> {
        let [schema, first, second] = join.steps.as_slice() else {
            return None;
        };
        if join.steps.iter().any(|step| !step.ahead.is_empty()) {
            // It is no join of three premises that share their variables.
            return None;
        }
        let triangle = Self {
            schema: schema.premise,
            facts: [first.premise, second.premise],
        };
        let [from_facts, _] = triangle.plans(&join.rule);
        let closes = !first.is_lookup() && second.is_lookup();
        let turned = !from_facts[1].is_lookup() && from_facts[2].is_lookup();
        (closes && turned).then_some(triangle)
    }
    /// The orders that start with a fact: by the other facts, or by the schema.
    fn plans(&self, rule: &Rule<Id>) -> [Vec<Step>; 2] {
        let [first, second] = self.facts;
        [
            rule.steps_in(&[first, second, self.schema]),
            rule.steps_in(&[first, self.schema, second]),
        ]
    }
    /// Whether the join from the schema reads the facts too often.
    pub async fn is_wide(&self, join: &Join, runs: &mut Runs) -> io::Result<bool> {
        let [schema, facts] =
            [self.schema, self.facts[0]].map(|premise| &join.rule.premises[premise]);
        let all = runs
            .rows(
                facts.relation,
                (self.facts[0], 0),
                Join::covered(facts.constants()),
            )
            .await?;
        let enough = Self::OFTEN * all.unwrap_or(0);
        let unbound = vec![Id::MIN; join.rule.variables];
        let mut bindings = Table::new(join.rule.variables);
        let mut read = 0;
        for run in join.sources[0].iter() {
            let mut rows = run.keys.range(Join::covered(schema.constants()));
            while let Some(keys) = rows.next().await? {
                for key in keys {
                    bindings.clear();
                    join.steps[0].bind(&key.triple(Order::Pos), &unbound, &mut bindings);
                    let Some(bound) = bindings.rows().next() else {
                        continue;
                    };
                    let wanted = Join::covered(join.steps[1].pattern(bound));
                    let runs = join.sources[1].iter();
                    read += runs.map(|run| run.keys.estimate(wanted)).sum::<u64>();
                    if read > enough {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }
    /// The joins from the facts. The first has the work, and chooses.
    pub async fn joins(
        &self,
        rule: &Rule<Id>,
        runs: &Runs,
        env: &Arc<Env>,
    ) -> io::Result<[Join; 2]> {
        let [mut choosing, chosen] = self
            .plans(rule)
            .map(|steps| Join::new(rule, steps, runs, 0));
        let schema = &chosen.sources[1];
        if let Some(pairs) = Pairs::load(&rule.premises[self.schema], schema, env).await? {
            let pairs = Arc::new(pairs);
            let mut known = vec![false; rule.variables];
            for step in &mut choosing.steps[..2] {
                rule.premises[step.premise].learn(&mut known);
                step.within = Some(Within::new(&pairs, &known));
            }
        }
        // Facts about one thing are next to each other in this order, and so are those
        // that the next step looks for.
        let copied = choosing.steps[1].copied();
        let mut driving = Vec::new();
        for run in choosing.sources[0].iter() {
            driving.push(run.ordered(env, copied).await?);
        }
        choosing.role = Role::Choosing(Driving {
            keys: driving,
            order: copied.order,
        });
        Ok([
            choosing,
            Join {
                role: Role::Chosen,
                ..chosen
            },
        ])
    }
}
/// The rows that a triangle starts with.
pub(super) struct Driving {
    // bounded: the runs of a relation.
    pub keys: Vec<Keys>,
    pub order: Order,
}

/// The pairs of terms that the schema has a statement about.
pub(super) struct Pairs {
    /// The variables of the rule that stand for them.
    variables: [usize; 2],
    // bounded: `Pairs::most` pairs.
    pairs: HashSet<[Id; 2]>,
    /// How many pairs have a term in each place.
    // bounded: as `pairs`.
    terms: [HashMap<Id, usize>; 2],
}
impl Pairs {
    /// How many may be in memory.
    fn most(env: &Env) -> usize {
        /// A pair in one table, and its terms in two others, which are half empty.
        const BYTES: u64 = 128;
        (env.budget.working() / 16 / BYTES) as usize
    }
    /// `None` if there are too many. The join then looks each one up.
    async fn load(schema: &Atom<Id>, runs: &Sources, env: &Env) -> io::Result<Option<Self>> {
        let [Slot::Variable(first), _, Slot::Variable(second)] = schema.fields() else {
            return Ok(None);
        };
        let mut all = Self {
            variables: [*first, *second],
            pairs: HashSet::new(),
            terms: [HashMap::new(), HashMap::new()],
        };
        for run in runs.iter() {
            let mut rows = run.keys.range(Join::covered(schema.constants()));
            while let Some(keys) = rows.next().await? {
                if all.pairs.len() + keys.len() > Self::most(env) {
                    return Ok(None);
                }
                for key in keys {
                    let [first, _, second] = key.triple(Order::Pos);
                    // No row is in two runs.
                    all.pairs.insert([first, second]);
                    *all.terms[0].entry(first).or_default() += 1;
                    *all.terms[1].entry(second).or_default() += 1;
                }
            }
        }
        Ok(Some(all))
    }
}
/// Leaves out partial matches that no statement of the schema completes.
pub(super) struct Within {
    pairs: Arc<Pairs>,
    known: [bool; 2],
}
impl Within {
    fn new(pairs: &Arc<Pairs>, known: &[bool]) -> Self {
        Self {
            pairs: pairs.clone(),
            known: pairs.variables.map(|variable| known[variable]),
        }
    }
    pub fn admits(&self, bindings: &[Id]) -> bool {
        let Pairs { pairs, terms, .. } = &*self.pairs;
        let values = self.pairs.variables.map(|variable| bindings[variable]);
        match self.known {
            [true, true] => pairs.contains(&values),
            [true, false] => terms[0].contains_key(&values[0]),
            [false, true] => terms[1].contains_key(&values[1]),
            [false, false] => true,
        }
    }
    /// How many pairs have the one term that is known.
    pub fn pairs_of(&self, bindings: &[Id]) -> usize {
        let place = usize::from(!self.known[0]);
        let term = bindings[self.pairs.variables[place]];
        self.pairs.terms[place].get(&term).copied().unwrap_or(0)
    }
}
