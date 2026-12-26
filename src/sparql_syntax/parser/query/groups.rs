use super::super::Parser;
use crate::sparql_syntax::query::{Element, ElementKind, GraphName, Group};
use crate::sparql_syntax::token::Punctuation;
use crate::sparql_syntax::{SyntaxError, SyntaxErrorReason, TriplesForm};

impl Parser<'_> {
    /// A group with its braces. It can be a sub-query.
    pub(super) fn group(&mut self) -> Result<Group, SyntaxError> {
        self.nested(|parser| {
            parser.expect(Punctuation::OpenBrace)?;
            let position = parser.position();
            if parser.at_word("SELECT") {
                let select = parser.sub_select()?;
                parser.expect(Punctuation::CloseBrace)?;
                let kind = ElementKind::Select(Box::new(select));
                return Ok(Group {
                    elements: vec![Element { position, kind }],
                });
            }
            parser.rest_of_group()
        })
    }
    fn rest_of_group(&mut self) -> Result<Group, SyntaxError> {
        let mut group = Group::default();
        loop {
            self.triples_block(&mut group)?;
            if self.accept(Punctuation::CloseBrace)? {
                return Ok(group);
            }
            let position = self.position();
            let kind = self.element()?;
            group.elements.push(Element { position, kind });
            self.accept(Punctuation::Dot)?;
        }
    }
    fn triples_block(&mut self, group: &mut Group) -> Result<(), SyntaxError> {
        if !self.at_triples() {
            return Ok(());
        }
        let position = self.position();
        let mut statements = Vec::new();
        self.triples(TriplesForm::Pattern, &mut statements)?;
        let items = statements.into_iter().map(|statement| statement.item);
        // Only filters can stand between the triples of one basic graph pattern.
        let mut before = group.elements.iter_mut().rev();
        let last = before.find(|element| !matches!(element.kind, ElementKind::Filter(_)));
        if let Some(Element {
            kind: ElementKind::Triples(all),
            ..
        }) = last
        {
            all.extend(items);
        } else {
            let kind = ElementKind::Triples(items.collect());
            group.elements.push(Element { position, kind });
        }
        Ok(())
    }
    fn element(&mut self) -> Result<ElementKind, SyntaxError> {
        const EXPECTED: &str = "a triple pattern, FILTER, BIND, OPTIONAL, UNION, MINUS, GRAPH, \
                                VALUES, a group or \"}\"";
        if self.at(Punctuation::OpenBrace) {
            return self.group_or_union();
        }
        if self.accept_word("FILTER")? {
            return self.value(false, Self::constraint).map(ElementKind::Filter);
        }
        if self.accept_word("BIND")? {
            self.expect(Punctuation::OpenParenthesis)?;
            let value = self.value(false, Self::expression)?;
            self.expect_word("AS")?;
            let variable = self.variable()?;
            self.expect(Punctuation::CloseParenthesis)?;
            return Ok(ElementKind::Bind(value, variable));
        }
        if self.accept_word("OPTIONAL")? {
            return self.group().map(ElementKind::Optional);
        }
        if self.accept_word("MINUS")? {
            return self.group().map(ElementKind::Minus);
        }
        if self.accept_word("VALUES")? {
            return self.table().map(ElementKind::Values);
        }
        if self.accept_word("GRAPH")? {
            let name = match self.at_variable() {
                true => GraphName::Variable(self.variable()?),
                false if self.at_iri() => GraphName::Iri(self.iri()?),
                false => return Err(self.unexpected("a variable or an IRI")),
            };
            return Ok(ElementKind::Graph(name, self.group()?));
        }
        for word in ["SERVICE", "LATERAL"] {
            if self.at_word(word) {
                return Err(self.error(SyntaxErrorReason::NotSupported(word.to_owned())));
            }
        }
        Err(self.unexpected(EXPECTED))
    }
    fn group_or_union(&mut self) -> Result<ElementKind, SyntaxError> {
        let first = self.group()?;
        if !self.at_word("UNION") {
            return Ok(ElementKind::Group(first));
        }
        let mut parts = vec![first];
        while self.accept_word("UNION")? {
            parts.push(self.group()?);
        }
        Ok(ElementKind::Union(parts))
    }
}
