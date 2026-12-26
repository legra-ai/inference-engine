use super::RuleParser;
use crate::sparql_rl::{
    Assignment, Element, Negation, ParseError, PathStart, RepeatedPath, RuleElement,
};
use crate::sparql_syntax::{Position, Punctuation, TriplesForm, TriplesItem};

/// Which elements a sequence can have besides triple patterns and filters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Sequence {
    Body,
    Negation,
    Group,
}
impl Sequence {
    const fn expected(self) -> &'static str {
        match self {
            Self::Body => "a triple pattern, FILTER, NOT, SET, GROUP or \"}\"",
            Self::Negation => "a triple pattern, FILTER or \"}\" (NOT can contain nothing else)",
            Self::Group => {
                "a triple pattern, FILTER, SET or \"}\" (GROUP can contain nothing else)"
            }
        }
    }
}

impl RuleParser<'_> {
    pub(super) fn body(&mut self) -> Result<Vec<RuleElement>, ParseError> {
        self.sequence(Sequence::Body)
    }
    /// Elements in braces.
    pub(super) fn sequence(&mut self, kind: Sequence) -> Result<Vec<RuleElement>, ParseError> {
        self.syntax.expect(Punctuation::OpenBrace)?;
        // bounded: `RuleLimits::body_elements`.
        let mut elements = Vec::new();
        self.triples(&mut elements)?;
        while !self.syntax.at(Punctuation::CloseBrace) {
            let position = self.syntax.position();
            let element = self.other_element(kind)?;
            self.push(position, element, &mut elements)?;
            self.syntax.accept(Punctuation::Dot)?;
            self.triples(&mut elements)?;
        }
        self.syntax.expect(Punctuation::CloseBrace)?;
        Ok(elements)
    }
    fn other_element(&mut self, kind: Sequence) -> Result<Element, ParseError> {
        if self.syntax.accept_word("FILTER")? {
            return Ok(Element::Filter(self.syntax.constraint()?));
        }
        if kind != Sequence::Negation && self.syntax.accept_word("SET")? {
            return self.assignment().map(Element::Set);
        }
        if kind == Sequence::Body {
            if self.syntax.accept_word("NOT")? {
                let graph = self.matched_graph()?;
                let body = self.sequence(Sequence::Negation)?;
                return Ok(Element::Not(Negation { graph, body }));
            }
            if self.syntax.accept_word("GROUP")? {
                return self.group().map(Element::Group);
            }
        }
        Err(self.syntax.unexpected(kind.expected()).into())
    }
    fn assignment(&mut self) -> Result<Assignment, ParseError> {
        self.syntax.expect(Punctuation::OpenParenthesis)?;
        let variable = self.syntax.variable()?;
        self.syntax.expect(Punctuation::Assign)?;
        let expression = self.syntax.expression()?;
        self.syntax.expect(Punctuation::CloseParenthesis)?;
        Ok(Assignment {
            variable,
            expression,
        })
    }
    pub(super) fn triples(&mut self, elements: &mut Vec<RuleElement>) -> Result<(), ParseError> {
        if !self.syntax.at_triples() {
            return Ok(());
        }
        // bounded: the triples of one block in a text of limited length.
        let mut statements = Vec::new();
        self.syntax.triples(TriplesForm::Pattern, &mut statements)?;
        for statement in statements {
            let position = statement.position;
            match statement.item {
                TriplesItem::Triple(triple) => {
                    self.push(position, Element::Triple(triple), elements)?;
                }
                TriplesItem::Path(path) => {
                    for item in path.expand(&mut || self.syntax.fresh_blank_node()) {
                        let element = match item {
                            TriplesItem::Triple(triple) => Element::Triple(triple),
                            TriplesItem::Path(path) => {
                                Element::Path(RepeatedPath::new(path, PathStart::Node))
                            }
                        };
                        self.push(position, element, elements)?;
                    }
                }
            }
        }
        Ok(())
    }
    fn push(
        &mut self,
        position: Position,
        element: Element,
        elements: &mut Vec<RuleElement>,
    ) -> Result<(), ParseError> {
        self.count(position)?;
        elements.push(RuleElement { position, element });
        Ok(())
    }
    /// Count an element of the body.
    pub(super) fn count(&mut self, position: Position) -> Result<(), ParseError> {
        let limit = self.limits.body_elements();
        self.elements += 1;
        if self.elements > limit {
            return Err(ParseError::BodyTooLong { position, limit });
        }
        Ok(())
    }
}
