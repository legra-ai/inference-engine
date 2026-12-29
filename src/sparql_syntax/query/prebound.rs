//! Queries that run with values for some of their variables, as those in shapes graphs do
//! (SHACL 1.2 SPARQL Extensions, "Pre-binding of Variables in SPARQL Queries").
use super::{ComputedKind, ElementKind, Group, Projection, Query, QueryForm, Select, Value};
use crate::sparql_syntax::{
    Expression, ParseOptions, Parser, Path, Position, SyntaxError, SyntaxErrorReason, Variable,
    query::Table,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::{error::Error, fmt};

/// What a query gets from outside.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Prebound {
    /// The variables that have another value each time the query runs, in the order of the
    /// columns with their values.
    // bounded: written out in a shapes graph, as the constants.
    pub columns: Vec<Variable>,
    /// Those that always have the same value.
    pub constants: Vec<(Variable, Term)>,
    /// Those that could have a value and have none, such as optional parameters. The query
    /// cannot give them one either.
    pub unbound: Vec<Variable>,
    pub path: PathVariable,
}

/// What the variable `PATH` is.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) enum PathVariable {
    /// A variable like any other.
    #[default]
    Ordinary,
    /// It can only be a predicate, and has no value. So it is in the constraints of node shapes.
    Predicate,
    /// It can only be a predicate, and stands for this path.
    Path(Path),
}
impl Prebound {
    fn is_empty(&self) -> bool {
        self.columns.is_empty() && self.constants.is_empty() && self.unbound.is_empty()
    }
    pub fn has(&self, variable: &Variable) -> bool {
        let mut constants = self.constants.iter();
        self.columns.contains(variable)
            || self.unbound.contains(variable)
            || constants.any(|(constant, _)| constant == variable)
    }
}

/// Why a query cannot run with these values.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum QueryError {
    /// It is no query.
    Syntax(SyntaxError),
    /// `MINUS` in a query with values from outside.
    Minus(Position),
    /// The query gives a value to a variable that has one before it starts.
    Prebound {
        /// Where it does that.
        position: Position,
        /// The variable.
        variable: Variable,
    },
    /// A variable with a value from outside stands in a `SELECT` with groups, outside of the
    /// aggregates, and is no key. SPARQL allows that for no variable.
    Ungrouped {
        /// Where the result of the `SELECT` starts.
        position: Position,
        /// The variable, as in the text.
        variable: String,
    },
}
impl QueryError {
    /// Where the problem is.
    #[must_use]
    pub const fn position(&self) -> Position {
        match self {
            Self::Syntax(error) => error.position(),
            Self::Minus(position)
            | Self::Prebound { position, .. }
            | Self::Ungrouped { position, .. } => *position,
        }
    }
}
impl From<SyntaxError> for QueryError {
    fn from(error: SyntaxError) -> Self {
        Self::Syntax(error)
    }
}
impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => error.fmt(f),
            Self::Minus(position) => write!(
                f,
                "{position}: MINUS is not allowed in a query that starts with values for its \
                 variables; FILTER NOT EXISTS usually says what is meant"
            ),
            Self::Prebound { position, variable } => write!(
                f,
                "{position}: the query cannot give {variable} a value, since that comes from outside"
            ),
            Self::Ungrouped { position, variable } => write!(
                f,
                "{position}: SPARQL does not allow {variable} beside an aggregate; use it in a \
                 BIND outside of this SELECT, or add it to GROUP BY"
            ),
        }
    }
}
impl Error for QueryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Syntax(error) => Some(error),
            _ => None,
        }
    }
}

impl Query {
    /// Read a query and check everything that does not depend on the data.
    pub fn read<'p>(
        text: &str,
        options: &ParseOptions,
        prefixes: impl IntoIterator<Item = (&'p str, &'p Iri<String>)>,
        prebound: &Prebound,
    ) -> Result<Self, QueryError> {
        let mut parser = Parser::new(text, options)?.for_queries(prefixes);
        parser.path.clone_from(&prebound.path);
        let query = parser.query()?;
        Self::checked(query, prebound)
    }
    /// Read `expression` as `SELECT (expression AS ?result) { }`.
    pub fn read_expression<'p>(
        text: &str,
        options: &ParseOptions,
        prefixes: impl IntoIterator<Item = (&'p str, &'p Iri<String>)>,
        prebound: &Prebound,
    ) -> Result<Self, QueryError> {
        let mut parser = Parser::new(text, options)?.for_queries(prefixes);
        parser.path.clone_from(&prebound.path);
        let query = parser.query_of_expression()?;
        Self::checked(query, prebound)
    }
    fn checked(query: Self, prebound: &Prebound) -> Result<Self, QueryError> {
        query.check().map_err(|error| prebound.explained(error))?;
        if !prebound.is_empty() {
            prebound.check_select(&query.select)?;
        }
        Ok(query)
    }
    /// The names of the values that its solutions have, unless it is `SELECT *` or no `SELECT`.
    pub fn columns(&self) -> Option<impl Iterator<Item = &Variable>> {
        match (&self.form, &self.select.projection) {
            (QueryForm::Select, Projection::Some(all)) => Some(all.iter().map(|one| &one.variable)),
            _ => None,
        }
    }
}
impl Prebound {
    /// The error with what helps for a variable that has one value.
    fn explained(&self, error: SyntaxError) -> QueryError {
        let mut names = self.columns.iter().chain(&self.unbound);
        let mut constants = self.constants.iter();
        match error.reason() {
            SyntaxErrorReason::Ungrouped(name)
                if names.any(|own| own.to_string() == *name)
                    || constants.any(|(own, _)| own.to_string() == *name) =>
            {
                QueryError::Ungrouped {
                    position: error.position(),
                    variable: name.clone(),
                }
            }
            _ => error.into(),
        }
    }
    fn refuse(&self, position: Position, variable: &Variable) -> Result<(), QueryError> {
        match self.has(variable) {
            true => Err(QueryError::Prebound {
                position,
                variable: variable.clone(),
            }),
            false => Ok(()),
        }
    }
    fn check_table(&self, table: &Table) -> Result<(), QueryError> {
        let mut variables = table.variables.iter();
        variables.try_for_each(|variable| self.refuse(table.position, variable))
    }
    fn check_group(&self, group: &Group) -> Result<(), QueryError> {
        for element in &group.elements {
            match &element.kind {
                ElementKind::Triples(_) => {}
                ElementKind::Filter(value) => self.check_value(value)?,
                ElementKind::Bind(value, variable) => {
                    self.check_value(value)?;
                    self.refuse(element.position, variable)?;
                }
                ElementKind::Group(inner)
                | ElementKind::Optional(inner)
                | ElementKind::Graph(_, inner) => self.check_group(inner)?,
                ElementKind::Union(parts) => {
                    parts.iter().try_for_each(|part| self.check_group(part))?;
                }
                ElementKind::Minus(_) => return Err(QueryError::Minus(element.position)),
                ElementKind::Values(table) => self.check_table(table)?,
                ElementKind::Select(select) => self.check_select(select)?,
            }
        }
        Ok(())
    }
    fn check_value(&self, value: &Value) -> Result<(), QueryError> {
        for part in &value.computed {
            match &part.kind {
                ComputedKind::Exists(group) => self.check_group(group)?,
                ComputedKind::Aggregate(aggregate) => {
                    if let Some(argument) = &aggregate.argument {
                        self.check_value(argument)?;
                    }
                }
            }
        }
        Ok(())
    }
    fn check_select(&self, select: &Select) -> Result<(), QueryError> {
        if let Projection::Some(all) = &select.projection {
            for one in all {
                if let Some(value) = &one.value {
                    self.refuse(one.position, &one.variable)?;
                    self.check_value(value)?;
                }
            }
        }
        self.check_group(&select.pattern)?;
        for key in select.keys.iter().flatten() {
            self.check_value(&key.value)?;
            if let Some(variable) = &key.variable
                && !matches!(&key.value.expression, Expression::Variable(own) if own == variable)
            {
                self.refuse(key.position, variable)?;
            }
        }
        for value in &select.having {
            self.check_value(value)?;
        }
        for key in &select.order {
            self.check_value(&key.value)?;
        }
        select
            .table
            .as_ref()
            .map_or(Ok(()), |table| self.check_table(table))
    }
}
