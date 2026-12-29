//! Messages with the values of a solution in them.
use super::QueryConstraint;
use crate::sparql_syntax::Variable;
use rdf_structural_model::{Literal, Term};

/// A part of a message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum MessagePart {
    Text(String),
    /// `{?name}` or `{$name}`: the value of a variable or a parameter.
    Value(Variable),
}
/// A message of a constraint, such as `"{?value} has no {$lang}"`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MessageTemplate {
    /// As the shapes graph has it, with its language.
    pub literal: Literal,
    // bounded: written out in the shapes graph.
    pub parts: Vec<MessagePart>,
}
impl MessageTemplate {
    pub fn new(literal: Literal) -> Self {
        // bounded: written out in the shapes graph.
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut rest = literal.lexical();
        while let Some(start) = rest.find('{') {
            text.push_str(&rest[..start]);
            rest = &rest[start..];
            if let Some((variable, after)) = Self::variable(rest) {
                if !text.is_empty() {
                    parts.push(MessagePart::Text(std::mem::take(&mut text)));
                }
                parts.push(MessagePart::Value(variable));
                rest = after;
            } else {
                text.push('{');
                rest = &rest[1..];
            }
        }
        text.push_str(rest);
        if !text.is_empty() {
            parts.push(MessagePart::Text(text));
        }
        Self { literal, parts }
    }
    /// A message without values, which says what it says also with braces in it.
    pub fn plain(literal: Literal) -> Self {
        let text = MessagePart::Text(literal.lexical().to_owned());
        Self {
            literal,
            parts: vec![text],
        }
    }
    /// The variable that a text starts with, and what follows it.
    fn variable(text: &str) -> Option<(Variable, &str)> {
        let text = text.strip_prefix('{')?;
        let text = text.strip_prefix(['?', '$'])?;
        let (name, after) = text.split_once('}')?;
        let is_name = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
        is_name.then(|| (Variable::new(name.to_owned()), after))
    }
    /// The variables whose values it needs.
    pub fn variables(&self) -> impl Iterator<Item = &Variable> {
        self.parts.iter().filter_map(|part| match part {
            MessagePart::Value(variable) => Some(variable),
            MessagePart::Text(_) => None,
        })
    }
}
impl MessageTemplate {
    /// The text with the values in their places. A variable without a value stays as it is
    /// written.
    fn text<'v>(&self, value: &impl Fn(&Variable) -> Option<&'v Term>) -> String {
        let parts = self.parts.iter().map(|part| match part {
            MessagePart::Text(text) => text.clone(),
            MessagePart::Value(variable) => match value(variable) {
                Some(Term::Literal(literal)) => literal.lexical().to_owned(),
                Some(Term::Iri(iri)) => format!("<{iri}>"),
                Some(Term::BlankNode(_)) => "a blank node".to_owned(),
                Some(_) => "a triple term".to_owned(),
                None => format!("{{?{}}}", variable.name()),
            },
        });
        parts.collect()
    }
    /// A literal of the same kind with another text.
    fn with(&self, text: &str) -> Literal {
        let literal = Literal::try_new(text.to_owned(), self.literal.metadata().clone());
        literal.expect("a text can have every language")
    }
}
impl QueryConstraint {
    /// The datatype of a literal that has several messages. No report shows it.
    const SEVERAL: &str = "urn:inference-engine:messages";

    /// Whether each result has messages of its own.
    pub fn has_values_in_messages(&self) -> bool {
        self.messages
            .iter()
            .any(|message| message.variables().next().is_some())
    }
    /// All messages of one result, as one literal.
    pub fn filled<'v>(&self, value: impl Fn(&Variable) -> Option<&'v Term>) -> Literal {
        if let [only] = &self.messages[..] {
            return only.with(&only.text(&value));
        }
        let texts = self.messages.iter().map(|message| message.text(&value));
        // A text can have any character, so its length says where it ends.
        let all: String = texts.map(|text| format!("{}:{text}", text.len())).collect();
        let datatype = Self::SEVERAL.parse().expect("it is an IRI");
        Literal::typed(&all, datatype).expect("no language belongs to the datatype")
    }
    /// The messages of a literal that [`Self::filled`] made. Any other one is a message itself.
    pub fn messages_from(&self, literal: &Literal) -> Vec<Literal> {
        if literal.metadata().datatype().as_str() != Self::SEVERAL {
            return vec![literal.clone()];
        }
        let mut rest = literal.lexical();
        let messages = self.messages.iter().map_while(|message| {
            let (length, after) = rest.split_once(':')?;
            let (text, after) = after.split_at_checked(length.parse().ok()?)?;
            rest = after;
            Some(message.with(text))
        });
        messages.collect()
    }
}
#[cfg(test)]
mod tests {
    use super::{MessagePart, MessageTemplate};
    use rdf_structural_model::Literal;

    #[test]
    fn values_stand_in_braces() {
        for (message, expected) in [
            ("", ""),
            ("plain", "[plain]"),
            ("{?value} is no {$lang}.", "<value>[ is no ]<lang>[.]"),
            ("{?a}{$b}", "<a><b>"),
            ("{{?a}}", "[{]<a>[}]"),
            // None of these is a variable.
            ("{a} {?} {? a} {?a", "[{a} {?} {? a} {?a]"),
        ] {
            let template = MessageTemplate::new(Literal::string(message));
            let parts = template.parts.iter().map(|part| match part {
                MessagePart::Text(text) => format!("[{text}]"),
                MessagePart::Value(variable) => format!("<{}>", variable.name()),
            });
            assert_eq!(parts.collect::<String>(), expected, "{message}");
        }
    }
}
