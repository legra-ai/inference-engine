use super::super::Parser;
use crate::sparql_syntax::query::{
    Duplicates, Element, ElementKind, Group, Projected, Projection, Query, QueryForm, Select,
};
use crate::sparql_syntax::token::{Punctuation, Token};
use crate::sparql_syntax::{
    Position, SyntaxError, SyntaxErrorReason, TriplePattern, TriplesForm, TriplesItem, Variable,
};

impl Parser<'_> {
    /// The whole text as one query. The rules that are no grammar are not checked.
    pub(crate) fn query(mut self) -> Result<Query, SyntaxError> {
        while self.accept_declaration()? || self.accept_version()?.is_some() {}
        let position = self.position();
        let query = if self.at_word("SELECT") {
            Query {
                form: QueryForm::Select,
                select: self.select()?,
            }
        } else if self.accept_word("ASK")? {
            Query {
                form: QueryForm::Ask,
                select: self.rest_of_select(position, Duplicates::Keep, Projection::none())?,
            }
        } else if self.accept_word("CONSTRUCT")? {
            self.construct(position)?
        } else if self.at_word("DESCRIBE") {
            let reason = SyntaxErrorReason::NotSupported("DESCRIBE".to_owned());
            return Err(self.error(reason));
        } else {
            return Err(self.unexpected("SELECT, ASK or CONSTRUCT"));
        };
        if !matches!(self.token, Token::End) {
            return Err(self.unexpected("the end of the query"));
        }
        Ok(query)
    }
    /// The whole text as the only value that a query selects, once.
    pub(crate) fn query_of_expression(mut self) -> Result<Query, SyntaxError> {
        let position = self.position();
        let value = self.value(true, Self::expression)?;
        if !matches!(self.token, Token::End) {
            return Err(self.unexpected("the end of the expression"));
        }
        let projected = Projected {
            position,
            variable: Variable::new("result".to_owned()),
            value: Some(value),
        };
        let projection = Projection::Some(vec![projected]);
        let nothing = Group::default();
        Ok(Query {
            form: QueryForm::Select,
            select: Select::new(position, Duplicates::Keep, projection, nothing),
        })
    }
    fn construct(&mut self, position: Position) -> Result<Query, SyntaxError> {
        if self.at(Punctuation::OpenBrace) {
            let template = self.template()?;
            let none = Projection::none();
            return Ok(Query {
                form: QueryForm::Construct(template),
                select: self.rest_of_select(position, Duplicates::Keep, none)?,
            });
        }
        self.refuse_dataset()?;
        self.expect_word("WHERE")?;
        let place = self.position();
        // The pattern is the template, too, so it has no paths.
        let template = self.template()?;
        let triples = template.iter().cloned().map(TriplesItem::Triple);
        let elements = vec![Element {
            position: place,
            kind: ElementKind::Triples(triples.collect()),
        }];
        let none = Projection::none();
        let mut select = Select::new(position, Duplicates::Keep, none, Group { elements });
        self.modifiers(&mut select)?;
        Ok(Query {
            form: QueryForm::Construct(template),
            select,
        })
    }
    fn template(&mut self) -> Result<Vec<TriplePattern>, SyntaxError> {
        self.expect(Punctuation::OpenBrace)?;
        let mut statements = Vec::new();
        if self.at_triples() {
            self.triples(TriplesForm::Template, &mut statements)?;
        }
        self.expect(Punctuation::CloseBrace)?;
        let items = statements.into_iter();
        let triples = items.filter_map(|statement| match statement.item {
            TriplesItem::Triple(triple) => Some(triple),
            TriplesItem::Path(_) => None,
        });
        Ok(triples.collect())
    }
    fn refuse_dataset(&self) -> Result<(), SyntaxError> {
        match self.at_word("FROM") {
            true => Err(self.error(SyntaxErrorReason::NotSupported("FROM".to_owned()))),
            false => Ok(()),
        }
    }
    pub(super) fn sub_select(&mut self) -> Result<Select, SyntaxError> {
        // The expressions around it have nothing to do with those in it.
        let outer = self.reading.take();
        let select = self.select();
        self.reading = outer;
        select
    }
    fn select(&mut self) -> Result<Select, SyntaxError> {
        let position = self.position();
        self.expect_word("SELECT")?;
        let duplicates = if self.accept_word("DISTINCT")? {
            Duplicates::Remove
        } else if self.accept_word("REDUCED")? {
            Duplicates::MayRemove
        } else {
            Duplicates::Keep
        };
        let projection = if self.accept(Punctuation::Star)? {
            Projection::All
        } else {
            Projection::Some(self.projected()?)
        };
        self.rest_of_select(position, duplicates, projection)
    }
    fn projected(&mut self) -> Result<Vec<Projected>, SyntaxError> {
        let mut all = Vec::new();
        loop {
            let position = self.position();
            if self.at_variable() {
                all.push(Projected {
                    position,
                    variable: self.variable()?,
                    value: None,
                });
            } else if self.accept(Punctuation::OpenParenthesis)? {
                let value = self.value(true, Self::expression)?;
                self.expect_word("AS")?;
                let variable = self.variable()?;
                self.expect(Punctuation::CloseParenthesis)?;
                all.push(Projected {
                    position,
                    variable,
                    value: Some(value),
                });
            } else if all.is_empty() {
                return Err(self.unexpected("a variable, \"(\" or \"*\""));
            } else {
                return Ok(all);
            }
        }
    }
    fn rest_of_select(
        &mut self,
        position: Position,
        duplicates: Duplicates,
        projection: Projection,
    ) -> Result<Select, SyntaxError> {
        self.refuse_dataset()?;
        self.accept_word("WHERE")?;
        let pattern = self.group()?;
        let mut select = Select::new(position, duplicates, projection, pattern);
        self.modifiers(&mut select)?;
        Ok(select)
    }
}
