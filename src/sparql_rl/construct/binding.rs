//! Queries with a value for some of their variables, such as `$this` or the parameters of a
//! template.
use super::{
    ConstructError, ConstructQuery, Part, PartKind, Pattern, SubSelect, UnsupportedSparql,
};
use crate::sparql_syntax::{
    BuiltInCall, BuiltInFunction, Expression, PredicatePattern, TermPattern, TriplePattern,
    Variable,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Literal;

/// What a variable of a query can stand for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum BoundValue {
    Iri(Iri<String>),
    Literal(Literal),
}
impl BoundValue {
    pub(crate) fn term(&self) -> TermPattern {
        match self {
            Self::Iri(iri) => TermPattern::Iri(iri.clone()),
            Self::Literal(literal) => TermPattern::Literal(literal.clone()),
        }
    }
    fn expression(&self) -> Expression {
        match self {
            Self::Iri(iri) => Expression::Iri(iri.clone()),
            Self::Literal(literal) => Expression::Literal(literal.clone()),
        }
    }
}
/// No triple can have a literal at this place.
struct Impossible;

/// Puts a value in the place of a variable.
struct Binding<'a> {
    variable: &'a Variable,
    value: &'a BoundValue,
}
impl ConstructQuery {
    /// The same query for one value of a variable.
    ///
    /// # Errors
    /// The query gives the variable a value itself, or uses it where only a variable can be.
    pub(crate) fn bind(
        mut self,
        variable: &Variable,
        value: &BoundValue,
    ) -> Result<Self, ConstructError> {
        let binding = Binding { variable, value };
        // A template that is no triple gives nothing.
        self.head
            .retain_mut(|template| binding.triple(template).is_ok());
        binding.pattern(&mut self.pattern)?;
        Ok(self)
    }
}
impl Binding<'_> {
    fn pattern(&self, pattern: &mut Pattern) -> Result<(), ConstructError> {
        pattern
            .parts
            .iter_mut()
            .try_for_each(|part| self.part(part))
    }
    fn part(&self, part: &mut Part) -> Result<(), ConstructError> {
        let position = part.position;
        match &mut part.kind {
            PartKind::Triple(triple) => {
                if self.triple(triple).is_err() {
                    part.kind = PartKind::Filter(Expression::truth(false));
                }
            }
            // Its start stays as the query has it: a value from outside is that of a variable
            // (SHACL 1.2 SPARQL Extensions, "Values Insertion"). It can also be a literal.
            PartKind::Path(path) => {
                for end in [&mut path.pattern.subject, &mut path.pattern.object] {
                    if *end == TermPattern::Variable(self.variable.clone()) {
                        *end = self.value.term();
                    }
                }
            }
            PartKind::Filter(condition) => self.replace_in(condition),
            PartKind::Absent(inner) | PartKind::Base(inner) | PartKind::Nested(inner) => {
                self.pattern(inner)?;
            }
            PartKind::Bind(assignment) | PartKind::Missing(assignment) => {
                if assignment.variable == *self.variable {
                    let variable = assignment.variable.clone();
                    return Err(ConstructError::Prebound { position, variable });
                }
                self.replace_in(&mut assignment.expression);
            }
            PartKind::Select(select) => self.select(select)?,
        }
        Ok(())
    }
    fn select(&self, select: &mut SubSelect) -> Result<(), ConstructError> {
        let others = |variables: &mut Vec<Variable>| variables.retain(|one| one != self.variable);
        others(&mut select.projection.variables);
        if let Some(keys) = &mut select.keys {
            others(keys);
        }
        for aggregate in &select.projection.aggregates {
            let position = aggregate.position;
            if aggregate.variable == *self.variable {
                let variable = aggregate.variable.clone();
                return Err(ConstructError::Prebound { position, variable });
            }
            if aggregate.call.argument.variable() == Some(self.variable) {
                let part = UnsupportedSparql::Aggregate;
                return Err(ConstructError::unsupported(position, part));
            }
        }
        self.pattern(&mut select.pattern)
    }
    fn replace_in(&self, expression: &mut Expression) {
        let taken = std::mem::replace(expression, Expression::truth(false));
        *expression = self.expression(taken);
    }
    fn expression(&self, expression: Expression) -> Expression {
        match expression {
            Expression::Variable(variable) if variable == *self.variable => self.value.expression(),
            Expression::Triple(triple) => self.triple_term(*triple),
            Expression::BuiltIn(call)
                if call.function == BuiltInFunction::Bound
                    && call.arguments == [Expression::Variable(self.variable.clone())] =>
            {
                Expression::truth(true)
            }
            other => other.with_parts(&mut |part| self.expression(part)),
        }
    }
    /// A triple term with a literal in a wrong place has no value, and only a call can say so.
    fn triple_term(&self, triple: TriplePattern) -> Expression {
        let mut replaced = triple.clone();
        if self.triple(&mut replaced).is_ok() {
            return Expression::Triple(Box::new(replaced));
        }
        let part = |term| match term {
            TermPattern::Variable(variable) => self.expression(Expression::Variable(variable)),
            TermPattern::Iri(iri) => Expression::Iri(iri),
            TermPattern::Literal(literal) => Expression::Literal(literal),
            TermPattern::Triple(inner) => self.triple_term(*inner),
            // The grammar has none in expressions.
            TermPattern::BlankNode(_) => Expression::truth(false),
        };
        Expression::BuiltIn(BuiltInCall {
            function: BuiltInFunction::Triple,
            arguments: vec![
                part(triple.subject),
                part(triple.predicate.into()),
                part(triple.object),
            ],
            base: None,
        })
    }
    fn triple(&self, triple: &mut TriplePattern) -> Result<(), Impossible> {
        self.term(&mut triple.subject)?;
        self.term(&mut triple.object)?;
        if matches!(triple.subject, TermPattern::Literal(_)) {
            return Err(Impossible);
        }
        if matches!(&triple.predicate, PredicatePattern::Variable(one) if one == self.variable) {
            let BoundValue::Iri(iri) = self.value else {
                return Err(Impossible);
            };
            triple.predicate = PredicatePattern::Iri(iri.clone());
        }
        Ok(())
    }
    fn term(&self, term: &mut TermPattern) -> Result<(), Impossible> {
        match term {
            TermPattern::Variable(variable) if variable == self.variable => {
                *term = self.value.term();
                Ok(())
            }
            TermPattern::Triple(triple) => self.triple(triple),
            _ => Ok(()),
        }
    }
}
