use crate::sparql_rl::{DataBlock, Import, MatchedGraph, ParseError, Rule, RuleLimits, RuleSet};
use crate::sparql_syntax::{
    ParseOptions, Parser, Punctuation, TriplePattern, TriplesForm, TriplesItem,
};
#[cfg(feature = "engine")]
use iri_rfc3987::Iri;

/// Reads a rule set.
pub(in crate::sparql_rl) struct RuleParser<'a> {
    pub(super) syntax: Parser<'a>,
    pub(super) limits: RuleLimits,
    /// Elements so far in the body of the current rule.
    pub(super) elements: usize,
    /// Variables so far that stand for the predicate of a step in a path.
    #[cfg(feature = "engine")]
    pub(super) predicates: usize,
}
impl<'a> RuleParser<'a> {
    pub fn new(
        text: &'a str,
        options: &ParseOptions,
        limits: &RuleLimits,
    ) -> Result<Self, ParseError> {
        Ok(Self {
            syntax: Parser::new(text, options)?,
            limits: *limits,
            elements: 0,
            #[cfg(feature = "engine")]
            predicates: 0,
        })
    }
    /// Reads a SPARQL query, which can use these prefixes.
    #[cfg(feature = "engine")]
    pub fn for_queries<'p>(
        mut self,
        prefixes: impl IntoIterator<Item = (&'p str, &'p Iri<String>)>,
    ) -> Self {
        self.syntax = self.syntax.for_queries(prefixes);
        self
    }
    pub fn rule_set(mut self) -> Result<RuleSet, ParseError> {
        let mut rules = RuleSet::default();
        while !self.syntax.at_end() {
            let position = self.syntax.position();
            if self.syntax.accept_declaration()? {
                continue;
            }
            if let Some(version) = self.syntax.accept_version()? {
                rules.versions.push(version);
            } else if self.syntax.accept_word("IMPORTS")? {
                let iri = self.syntax.iri()?;
                rules.imports.push(Import { position, iri });
            } else if self.syntax.accept_word("DATA")? {
                let triples = self.triples_in_braces(TriplesForm::Data)?;
                rules.data.push(DataBlock { position, triples });
            } else if self.syntax.at_word("RULE") {
                let limit = self.limits.rules();
                if rules.rules.len() == limit {
                    return Err(ParseError::TooManyRules { position, limit });
                }
                let rule = self.rule()?;
                rules.rules.push(rule);
            } else {
                let expected = "RULE, DATA, PREFIX, BASE, VERSION or IMPORTS";
                return Err(self.syntax.unexpected(expected).into());
            }
        }
        Ok(rules)
    }
    fn rule(&mut self) -> Result<Rule, ParseError> {
        let position = self.syntax.position();
        self.syntax.expect_word("RULE")?;
        let name = if self.syntax.at_iri() {
            Some(self.syntax.iri()?)
        } else {
            None
        };
        let head = self.triples_in_braces(TriplesForm::Template)?;
        self.syntax.expect_word("WHERE")?;
        let graph = self.matched_graph()?;
        self.elements = 0;
        let body = self.body()?;
        Ok(Rule {
            position,
            source: None,
            name,
            head,
            graph,
            body,
        })
    }
    /// `GROUND` or nothing.
    pub(super) fn matched_graph(&mut self) -> Result<MatchedGraph, ParseError> {
        Ok(if self.syntax.accept_word("GROUND")? {
            MatchedGraph::Base
        } else {
            MatchedGraph::Everything
        })
    }
    /// The triples of a head or data block.
    pub(super) fn triples_in_braces(
        &mut self,
        form: TriplesForm,
    ) -> Result<Vec<TriplePattern>, ParseError> {
        self.syntax.expect(Punctuation::OpenBrace)?;
        // bounded: the triples of one block in a text of limited length.
        let mut statements = Vec::new();
        if self.syntax.at_triples() {
            self.syntax.triples(form, &mut statements)?;
        }
        if !self.syntax.at(Punctuation::CloseBrace) {
            return Err(self.syntax.unexpected("a triple or \"}\"").into());
        }
        self.syntax.expect(Punctuation::CloseBrace)?;
        let mut triples = Vec::with_capacity(statements.len());
        for statement in statements {
            match statement.item {
                TriplesItem::Triple(triple) => triples.push(triple),
                TriplesItem::Path(_) => unreachable!("only patterns have paths"),
            }
        }
        Ok(triples)
    }
}
