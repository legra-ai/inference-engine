//! Shapes that the focus nodes of a rule have to conform to.
use super::{Choice, INTEGER, Parts as _, SH, TYPE};

const LISTS: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

fn integer(value: usize) -> String {
    format!("\"{value}\"^^<{INTEGER}>")
}
#[derive(Debug)]
pub enum Constraint {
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
    pub path: Option<&'static str>,
    constraints: Vec<Constraint>,
    pub nested: Vec<Shape>,
    pub severity: Option<&'static str>,
    pub deactivated: bool,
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
            severity: [None, Some("Info"), Some("Warning"), Some("Debug")][choice.below(4)],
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
    pub fn constraints(&self) -> impl Iterator<Item = &Constraint> {
        let kind = std::mem::discriminant::<Constraint>;
        let all = self.constraints.iter().enumerate();
        let first = all.filter(move |(place, constraint)| {
            let mut before = self.constraints[..*place].iter();
            before.all(|other| kind(other) != kind(constraint))
        });
        first.map(|(_, constraint)| constraint)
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
}
