//! Values for all nodes of an expression together, as queries inside a query.
use super::{calculation::Translation, evaluation::Evaluation};
use crate::shacl::{ShapeError, ShapeProblem, UnsupportedCase};
use crate::sparql_rl::{
    AggregateArgument, AggregateFunction, Combined, Expression, Group as Counted, Position,
    RuleElement, Target, Variable,
};
use crate::sparql_syntax::query::{
    Aggregate, AggregateKind, Computed, ComputedKind, Duplicates, ElementKind, Group, GroupKey,
    Projected, Projection, Select, Value,
};

impl From<AggregateFunction> for AggregateKind {
    fn from(function: AggregateFunction) -> Self {
        match function {
            AggregateFunction::Count => Self::Count,
            AggregateFunction::Min => Self::Min,
            AggregateFunction::Max => Self::Max,
            AggregateFunction::Sum => Self::Sum,
        }
    }
}
impl Translation<'_> {
    /// More variables for what is calculated inside are too many.
    const MOST: usize = 1 << 12;

    /// `{ SELECT $this (COUNT(DISTINCT ?node) AS ?number) { } GROUP BY $this }`
    pub(super) fn counted(&mut self, counted: &Counted) -> Result<ElementKind, ShapeError> {
        let mut results = Vec::with_capacity(counted.aggregates.len());
        for one in &counted.aggregates {
            let AggregateArgument::Variable(argument) = &one.call.argument else {
                unreachable!("an expression counts the values of a variable");
            };
            let argument = Self::plain(Expression::Variable(argument.clone()));
            let count = Aggregate {
                kind: one.call.function.into(),
                distinct: one.call.distinct,
                argument: Some(Box::new(argument)),
            };
            results.push(self.aggregate(one.variable.clone(), count));
        }
        let pattern = self.group(&counted.pattern)?;
        Ok(Self::grouped(&counted.keys, None, results, pattern))
    }
    /// `{ SELECT $this (SUM(DISTINCT ?node) AS ?sum) { { } UNION { } } GROUP BY $this }`
    pub(super) fn combined(
        &mut self,
        combined: &Combined,
        before: &[RuleElement],
    ) -> Result<ElementKind, ShapeError> {
        let given = [Target::node(), Evaluation::value_node()];
        // A variable of the patterns before it has no value inside, unless they are there too.
        let before = match combined.keys.iter().all(|key| given.contains(key)) {
            true => &[],
            false => before,
        };
        let (made, property) = (&self.evaluation.made, combined.function.property());
        if before.iter().any(|part| made.contains(part)) {
            // It would be another term inside.
            let case = UnsupportedCase::NewTerm;
            return self.evaluation.unsupported_case(property, case);
        }
        if self.tests > Self::MOST {
            // What is before it is there again in each source, with all that is inside.
            let owner = self.evaluation.rule;
            return Err(owner.error(property, ShapeProblem::TooLarge));
        }
        self.tests += 1;
        let node = Variable::new(format!("test {}", self.tests));
        let mut sources = Vec::with_capacity(combined.sources.len());
        for source in &combined.sources {
            let mut group = self.group(&[before, &source.elements].concat())?;
            let found = Self::plain(source.node.clone().into());
            group
                .elements
                .push(Self::here(ElementKind::Bind(found, node.clone())));
            sources.push(group);
        }
        let result = Aggregate {
            kind: combined.function.into(),
            distinct: true,
            argument: Some(Box::new(Self::plain(Expression::Variable(node)))),
        };
        let result = self.aggregate(combined.variable.clone(), result);
        let pattern = Group {
            elements: vec![Self::here(ElementKind::Union(sources))],
        };
        // The constant is there so that nothing matches without a node.
        let one = Expression::Literal(Evaluation::boolean(true));
        let all = combined.keys.is_empty().then_some(one);
        Ok(Self::grouped(&combined.keys, all, vec![result], pattern))
    }
    /// `(COUNT(?node) AS ?number)`
    fn aggregate(&mut self, variable: Variable, aggregate: Aggregate) -> Projected {
        self.tests += 1;
        let result = Variable::new(format!("test {}", self.tests));
        Projected {
            position: Position::START,
            variable,
            value: Some(Value {
                expression: Expression::Variable(result.clone()),
                computed: vec![Computed {
                    position: Position::START,
                    variable: result,
                    kind: ComputedKind::Aggregate(aggregate),
                }],
            }),
        }
    }
    /// A query inside for each value of the keys.
    fn grouped(
        keys: &[Variable],
        constant: Option<Expression>,
        results: Vec<Projected>,
        pattern: Group,
    ) -> ElementKind {
        let projected = keys.iter().map(|key| Projected {
            position: Position::START,
            variable: key.clone(),
            value: None,
        });
        let projection = Projection::Some(projected.chain(results).collect());
        let mut select = Select::new(Position::START, Duplicates::Keep, projection, pattern);
        let keys = keys.iter().map(|key| GroupKey {
            position: Position::START,
            value: Self::plain(Expression::Variable(key.clone())),
            variable: Some(key.clone()),
        });
        let constant = constant.map(|constant| GroupKey {
            position: Position::START,
            value: Self::plain(constant),
            variable: None,
        });
        let keys: Vec<_> = keys.chain(constant).collect();
        // Without a key there is one group, also if nothing matches.
        select.keys = (!keys.is_empty()).then_some(keys);
        ElementKind::Select(Box::new(select))
    }
}
