//! Messages with the values of a solution in them.
use crate::sparql_syntax::Variable;
use rdf_structural_model::Literal;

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
