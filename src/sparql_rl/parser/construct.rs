use super::RuleParser;
use crate::sparql_rl::construct::{
    ConstructError, ConstructQuery, Part, PartKind, Pattern, Projection, SubSelect,
    UnsupportedSparql as Unsupported,
};
use crate::sparql_rl::{AggregateAssignment, Assignment, Element, RepeatedPath, RuleElement};
use crate::sparql_syntax::{
    PathPattern, Position, Punctuation, SyntaxError, SyntaxErrorReason, TriplesForm, Variable,
};

type Parsed<T> = Result<T, ConstructError>;

/// How deep groups can nest. Reading one needs some of the stack.
const MOST_LEVELS: usize = 32;

/// The graph with the statements of the input alone.
const BASE_GRAPH: &str = "urn:graph:base";

impl RuleParser<'_> {
    /// Reads the whole text as one `CONSTRUCT` query.
    pub fn construct(mut self) -> Parsed<ConstructQuery> {
        while self.syntax.accept_declaration()? || self.syntax.accept_version()?.is_some() {}
        let position = self.syntax.position();
        self.syntax.expect_word("CONSTRUCT")?;
        let template = if self.syntax.at(Punctuation::OpenBrace) {
            Some(self.triples_in_braces(TriplesForm::Template)?)
        } else {
            None
        };
        if self.syntax.at_word("FROM") {
            return Err(self.unsupported(Unsupported::Dataset));
        }
        let query = match template {
            Some(head) => {
                self.syntax.accept_word("WHERE")?;
                let pattern = self.pattern(MOST_LEVELS)?;
                ConstructQuery {
                    position,
                    head,
                    pattern,
                }
            }
            None => self.short_form(position)?,
        };
        self.refuse_modifiers()?;
        if !self.syntax.at_end() {
            return Err(self.syntax.unexpected("the end of the query").into());
        }
        query.with_steps(&mut || self.predicate())
    }
    fn predicate(&mut self) -> Variable {
        self.predicates += 1;
        Variable::for_step(self.predicates)
    }
    /// `CONSTRUCT WHERE { ... }`, whose triple patterns are the template too.
    fn short_form(&mut self, position: Position) -> Parsed<ConstructQuery> {
        self.syntax.expect_word("WHERE")?;
        let place = self.syntax.position();
        // The grammar has no paths here, as in a template.
        let head = self.triples_in_braces(TriplesForm::Template)?;
        let parts = head.iter().map(|triple| Part {
            position: place,
            kind: PartKind::Triple(triple.clone()),
        });
        let pattern = Pattern {
            parts: parts.collect(),
        };
        Ok(ConstructQuery {
            position,
            head,
            pattern,
        })
    }
    fn refuse_modifiers(&self) -> Parsed<()> {
        let mut words = ["GROUP", "HAVING", "ORDER", "LIMIT", "OFFSET"].into_iter();
        if words.any(|word| self.syntax.at_word(word)) {
            return Err(self.unsupported(Unsupported::Modifier));
        }
        if self.syntax.at_word("VALUES") {
            return Err(self.unsupported(Unsupported::Values));
        }
        Ok(())
    }
    const fn unsupported(&self, part: Unsupported) -> ConstructError {
        ConstructError::unsupported(self.syntax.position(), part)
    }
    /// A group with its braces.
    fn pattern(&mut self, levels: usize) -> Parsed<Pattern> {
        self.syntax.expect(Punctuation::OpenBrace)?;
        self.rest_of_pattern(levels)
    }
    /// A group after its first brace.
    fn rest_of_pattern(&mut self, levels: usize) -> Parsed<Pattern> {
        let Some(levels) = levels.checked_sub(1) else {
            let reason = SyntaxErrorReason::NestedTooDeep { limit: MOST_LEVELS };
            return Err(SyntaxError::new(self.syntax.position(), reason).into());
        };
        // bounded: `RuleLimits::body_elements`.
        let mut parts = Vec::new();
        self.triple_parts(&mut parts)?;
        while !self.syntax.at(Punctuation::CloseBrace) {
            let position = self.syntax.position();
            let kind = self.other_part(levels)?;
            self.count(position)?;
            parts.push(Part { position, kind });
            self.syntax.accept(Punctuation::Dot)?;
            self.triple_parts(&mut parts)?;
        }
        self.syntax.expect(Punctuation::CloseBrace)?;
        Ok(Pattern { parts })
    }
    fn triple_parts(&mut self, parts: &mut Vec<Part>) -> Parsed<()> {
        // bounded: `RuleLimits::body_elements`.
        let mut elements: Vec<RuleElement> = Vec::new();
        self.triples(&mut elements)?;
        // Those of paths. Between patterns they would split the block that a blank node is in.
        // bounded: `RuleLimits::body_elements`.
        let mut filters = Vec::new();
        for RuleElement { position, element } in elements {
            match element {
                Element::Triple(triple) => parts.push(Part {
                    position,
                    kind: PartKind::Triple(triple),
                }),
                Element::Path(RepeatedPath { pattern: path, .. }) => {
                    self.path_parts(position, path, parts, &mut filters)?;
                }
                _ => unreachable!("a block of triples has nothing else"),
            }
        }
        parts.append(&mut filters);
        Ok(())
    }
    fn path_parts(
        &mut self,
        position: Position,
        path: PathPattern,
        parts: &mut Vec<Part>,
        filters: &mut Vec<Part>,
    ) -> Parsed<()> {
        if path.is_negated() {
            // What it becomes depends on the whole query, and can be a pattern and a filter.
            self.count(position)?;
            let kind = PartKind::Path(RepeatedPath::of_query(path));
            parts.push(Part { position, kind });
            return Ok(());
        }
        let kinds = path.parts(self.predicate());
        let kinds = kinds.map_err(|part| ConstructError::unsupported(position, part))?;
        for kind in kinds {
            if matches!(kind, PartKind::Filter(_)) {
                self.count(position)?;
                filters.push(Part { position, kind });
            } else {
                parts.push(Part { position, kind });
            }
        }
        Ok(())
    }
    fn other_part(&mut self, levels: usize) -> Parsed<PartKind> {
        const EXPECTED: &str = "a triple pattern, FILTER, BIND, a group or \"}\"";
        if self.syntax.accept_word("FILTER")? {
            return self.filter(levels);
        }
        if self.syntax.accept_word("BIND")? {
            return self.bind().map(PartKind::Bind);
        }
        if self.syntax.at_word("GRAPH") {
            return self.graph(levels).map(PartKind::Base);
        }
        if self.syntax.accept(Punctuation::OpenBrace)? {
            let kind = match self.syntax.at_word("SELECT") {
                true => PartKind::Select(self.select(levels)?),
                false => PartKind::Nested(self.rest_of_pattern(levels)?),
            };
            if self.syntax.at_word("UNION") {
                return Err(self.unsupported(Unsupported::Union));
            }
            return Ok(kind);
        }
        for (word, part) in [
            ("OPTIONAL", Unsupported::Optional),
            ("MINUS", Unsupported::Minus),
            ("VALUES", Unsupported::Values),
            ("SERVICE", Unsupported::Service),
            ("LATERAL", Unsupported::Lateral),
        ] {
            if self.syntax.at_word(word) {
                return Err(self.unsupported(part));
            }
        }
        Err(self.syntax.unexpected(EXPECTED).into())
    }
    fn filter(&mut self, levels: usize) -> Parsed<PartKind> {
        if self.syntax.at_word("EXISTS") {
            return Err(self.unsupported(Unsupported::Exists));
        }
        if self.syntax.accept_word("NOT")? {
            self.syntax.expect_word("EXISTS")?;
            return self.pattern(levels).map(PartKind::Absent);
        }
        let condition = self.syntax.constraint();
        let condition = condition.map_err(Self::about_exists)?;
        Ok(PartKind::Filter(condition))
    }
    /// `EXISTS` inside an expression looks like a function without parentheses.
    fn about_exists(error: SyntaxError) -> ConstructError {
        let is_exists = |word: &str| {
            ["EXISTS", "NOT"]
                .iter()
                .any(|w| w.eq_ignore_ascii_case(word))
        };
        match error.reason() {
            SyntaxErrorReason::UnknownFunction(word) if is_exists(word) => {
                ConstructError::unsupported(error.position(), Unsupported::Exists)
            }
            _ => error.into(),
        }
    }
    fn bind(&mut self) -> Parsed<Assignment> {
        self.syntax.expect(Punctuation::OpenParenthesis)?;
        let expression = self.syntax.expression();
        let expression = expression.map_err(Self::about_exists)?;
        self.syntax.expect_word("AS")?;
        let variable = self.syntax.variable()?;
        self.syntax.expect(Punctuation::CloseParenthesis)?;
        Ok(Assignment {
            variable,
            expression,
        })
    }
    fn graph(&mut self, levels: usize) -> Parsed<Pattern> {
        let refusal = self.unsupported(Unsupported::Graph);
        self.syntax.expect_word("GRAPH")?;
        if !self.syntax.at_iri() || self.syntax.iri()?.as_str() != BASE_GRAPH {
            return Err(refusal);
        }
        self.pattern(levels)
    }
    /// A `SELECT` with the brace after it.
    fn select(&mut self, levels: usize) -> Parsed<SubSelect> {
        self.syntax.expect_word("SELECT")?;
        let distinct = self.syntax.accept_word("DISTINCT")?;
        if self.syntax.at_word("REDUCED") || self.syntax.at(Punctuation::Star) {
            return Err(self.unsupported(Unsupported::Select));
        }
        let projection = self.projection()?;
        self.syntax.accept_word("WHERE")?;
        let pattern = self.pattern(levels)?;
        let keys = if self.syntax.accept_word("GROUP")? {
            self.syntax.expect_word("BY")?;
            // bounded: written out in one query.
            let mut keys = Vec::new();
            while self.syntax.at_variable() {
                keys.push(self.syntax.variable()?);
            }
            Some(keys)
        } else {
            None
        };
        self.refuse_modifiers()?;
        self.syntax.expect(Punctuation::CloseBrace)?;
        Ok(SubSelect {
            distinct,
            projection,
            pattern,
            keys,
        })
    }
    fn projection(&mut self) -> Parsed<Projection> {
        let mut projection = Projection::default();
        loop {
            if self.syntax.at_variable() {
                projection.variables.push(self.syntax.variable()?);
            } else if self.syntax.accept(Punctuation::OpenParenthesis)? {
                let position = self.syntax.position();
                let call = self.syntax.aggregate_call();
                let call = call
                    .map_err(|_| ConstructError::unsupported(position, Unsupported::Aggregate))?;
                if !self.syntax.at_word("AS") {
                    return Err(ConstructError::unsupported(
                        position,
                        Unsupported::Aggregate,
                    ));
                }
                self.syntax.expect_word("AS")?;
                let variable = self.syntax.variable()?;
                self.syntax.expect(Punctuation::CloseParenthesis)?;
                projection.aggregates.push(AggregateAssignment {
                    position,
                    variable,
                    call,
                });
            } else {
                break;
            }
        }
        if projection.variables.is_empty() && projection.aggregates.is_empty() {
            return Err(self.syntax.unexpected("a variable or \"(\"").into());
        }
        Ok(projection)
    }
}
