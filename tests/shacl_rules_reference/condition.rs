//! Shapes that the focus nodes of a rule have to conform to, checked node by node.
use super::{INTEGER, Parts as _, Reference, SH, TYPE};
use crate::engine_support::Choice;
use oxigraph::model::Term as OxTerm;

const LISTS: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

fn integer(value: usize) -> String {
    format!("\"{value}\"^^<{INTEGER}>")
}
#[derive(Debug)]
enum Constraint {
    MinCount(usize),
    MaxCount(usize),
    HasValue(String),
    In([String; 2]),
    Class(&'static str),
    Kind(&'static str),
    MinInclusive(usize),
}
#[derive(Debug)]
pub struct Shape {
    path: Option<&'static str>,
    constraints: Vec<Constraint>,
    nested: Vec<Shape>,
    severity: Option<&'static str>,
    deactivated: bool,
}
impl Shape {
    pub fn new(choice: &mut Choice, path: Option<&'static str>, depth: usize) -> Self {
        let nested = if depth == 0 { 0 } else { choice.below(3) };
        let nested = (0..nested).map(|_| {
            let path = choice.of(&["<urn:p>", "<urn:q>", "<urn:p>", "<urn:r>"]);
            Self::new(choice, Some(path), depth - 1)
        });
        let nested: Vec<_> = nested.collect();
        let constraints = (0..1 + choice.below(2)).map(|_| Constraint::new(choice, path.is_some()));
        Self {
            path,
            constraints: constraints.collect(),
            nested,
            severity: [None, None, Some("Warning"), Some("Info")][choice.below(4)],
            deactivated: choice.below(12) == 0,
        }
    }
    pub fn statements(&self, name: &str, text: &mut String) {
        let mut add = |property: &str, value: &str| {
            *text += &format!("<{name}> <{SH}{property}> {value} .\n");
        };
        if let Some(path) = self.path {
            add("path", path);
        }
        if let Some(severity) = self.severity {
            add("severity", &format!("<{SH}{severity}>"));
        }
        if self.deactivated {
            add(
                "deactivated",
                "\"true\"^^<http://www.w3.org/2001/XMLSchema#boolean>",
            );
        }
        // A property can have several values only for some constraints.
        let mut known: Vec<&str> = Vec::new();
        let mut lists = String::new();
        for constraint in self.constraints() {
            let (property, value) = match constraint {
                Constraint::MinCount(count) => ("minCount", integer(*count)),
                Constraint::MaxCount(count) => ("maxCount", integer(*count)),
                Constraint::HasValue(value) => ("hasValue", value.clone()),
                Constraint::Class(class) => ("class", (*class).to_owned()),
                Constraint::Kind(kind) => ("nodeKind", format!("<{SH}{kind}>")),
                Constraint::MinInclusive(least) => ("minInclusive", integer(*least)),
                Constraint::In([one, other]) => {
                    let cells = [format!("<{name}:one>"), format!("<{name}:other>")];
                    let nil = format!("<{LISTS}nil>");
                    for (cell, value, rest) in
                        [(&cells[0], one, &cells[1]), (&cells[1], other, &nil)]
                    {
                        lists += &format!("{cell} <{LISTS}first> {value} .\n");
                        lists += &format!("{cell} <{LISTS}rest> {rest} .\n");
                    }
                    ("in", cells[0].clone())
                }
            };
            known.push(property);
            add(property, &value);
        }
        *text += &lists;
        for (place, shape) in self.nested.iter().enumerate() {
            let nested = format!("{name}:{place}");
            *text += &format!("<{name}> <{SH}property> <{nested}> .\n");
            shape.statements(&nested, text);
        }
        if self.path.is_none() {
            *text += &format!("<{name}> <{TYPE}> <{SH}NodeShape> .\n");
        }
    }
    /// The first one of each kind.
    fn constraints(&self) -> impl Iterator<Item = &Constraint> {
        let kind = std::mem::discriminant::<Constraint>;
        let all = self.constraints.iter().enumerate();
        let first = all.filter(move |(place, constraint)| {
            let mut before = self.constraints[..*place].iter();
            before.all(|other| kind(other) != kind(constraint))
        });
        first.map(|(_, constraint)| constraint)
    }
    pub fn conforms(&self, node: &OxTerm, facts: &Reference) -> bool {
        if self.deactivated {
            return true;
        }
        let values: Vec<_> = match self.path {
            None => vec![node.clone()],
            Some(path) => {
                let rows = facts.objects(Some(node), path).into_iter();
                rows.map(|(_, value)| value).collect()
            }
        };
        let holds = |constraint: &Constraint| constraint.holds(&values, facts);
        let own = self.severity == Some("Info") || self.constraints().all(holds);
        let nested = |value| self.nested.iter().all(|shape| shape.conforms(value, facts));
        own && values.iter().all(nested)
    }
}
impl Constraint {
    fn value(choice: &mut Choice) -> String {
        match choice.below(3) {
            0 => integer(choice.below(3)),
            _ => choice.node(),
        }
    }
    fn new(choice: &mut Choice, has_path: bool) -> Self {
        match choice.below(if has_path { 12 } else { 4 }) {
            0 => Self::In([(); 2].map(|()| Self::value(choice))),
            1 | 2 => Self::Class(choice.class()),
            3 => Self::Kind(choice.of(&["IRI", "Literal", "IRIOrLiteral", "BlankNodeOrIRI"])),
            4..7 => Self::MinCount(1 + choice.below(2)),
            7..10 => Self::MaxCount(choice.below(3)),
            10 => Self::HasValue(Self::value(choice)),
            _ => Self::MinInclusive(choice.below(3)),
        }
    }
    fn holds(&self, values: &[OxTerm], facts: &Reference) -> bool {
        let number = |value: &OxTerm| match value {
            OxTerm::Literal(literal) => literal.value().parse().ok(),
            _ => None::<usize>,
        };
        match self {
            Self::MinCount(least) => values.len() >= *least,
            Self::MaxCount(most) => values.len() <= *most,
            Self::HasValue(wanted) => values.iter().any(|value| value.to_string() == *wanted),
            Self::In(known) => values
                .iter()
                .all(|value| known.contains(&value.to_string())),
            Self::Class(class) => {
                let instances = facts.instances(class);
                values
                    .iter()
                    .all(|value| instances.contains(&value.to_string()))
            }
            Self::Kind(kind) => values.iter().all(|value| {
                kind.contains(match value {
                    OxTerm::NamedNode(_) => "IRI",
                    OxTerm::Literal(_) => "Literal",
                    _ => "BlankNode",
                })
            }),
            Self::MinInclusive(least) => values
                .iter()
                .all(|value| number(value).is_some_and(|value| value >= *least)),
        }
    }
}
