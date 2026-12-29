//! Random patterns. Each can be written as it is, and with values in it for another engine.
use super::generated_select::Select;
use super::steps::RandomPath;
use std::{collections::BTreeSet, fmt::Write as _};

/// Numbers that are the same in every run.
pub(super) struct Random(pub u64);
impl Random {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 8) as usize % limit
    }
    pub fn one<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())].clone()
    }
    pub fn is_one_of(&mut self, count: usize) -> bool {
        self.below(count) == 0
    }
}
pub(super) const TERMS: [&str; 10] = [
    ":a",
    ":b",
    ":c",
    ":d",
    "1",
    "2",
    "\"x\"",
    "true",
    ":absent",
    "<<( :a :p :b )>>",
];
const PROPERTIES: [&str; 4] = [":p", ":q", ":r", ":s"];

#[derive(Clone, Debug)]
pub(super) enum Element {
    /// Triples and paths, and the same without alternatives in the paths.
    Triples(String, Vec<String>),
    Group(Vec<Element>),
    Union(Vec<Vec<Element>>),
    Optional(Vec<Element>),
    Minus(Vec<Element>),
    /// A text with a place for the pattern of an `EXISTS`.
    Filter(String, Option<Vec<Element>>),
    Bind(String, String),
    Values(String),
    Select(Box<Select>),
}
impl Element {
    /// The variables that stand in the text where a solution gets them.
    pub fn visible(&self, found: &mut BTreeSet<String>) {
        let mut read = |text: &str| {
            let words = text.split(|c: char| !c.is_alphanumeric() && c != '?');
            let variables = words.filter(|word| word.len() > 1 && word.starts_with('?'));
            found.extend(variables.map(str::to_owned));
        };
        match self {
            Self::Triples(text, _) => read(text),
            Self::Values(text) => read(text),
            Self::Bind(_, variable) => read(variable),
            Self::Filter(..) | Self::Minus(_) => {}
            Self::Group(group) | Self::Optional(group) => {
                group.iter().for_each(|element| element.visible(found));
            }
            Self::Union(parts) => {
                let mut elements = parts.iter().flatten();
                elements.by_ref().for_each(|element| element.visible(found));
            }
            Self::Select(select) => {
                select
                    .values
                    .iter()
                    .for_each(|(_, variable)| read(variable));
                match &select.variables {
                    Some(variables) => found.extend(variables.iter().cloned()),
                    None => select
                        .group
                        .iter()
                        .for_each(|element| element.visible(found)),
                }
            }
        }
    }
}
/// Writes a pattern.
pub(super) struct Writer<'v> {
    /// `VALUES` that stand wherever values from outside are, so at the begin of each group and in
    /// each pattern.
    pub values: Option<&'v str>,
    /// Their terms, for the places where groups are the solutions.
    pub constants: Vec<(&'v str, &'v str)>,
    /// Whether paths can have alternatives.
    pub has_alternatives: bool,
}
impl Writer<'_> {
    /// A text in which some variables stand as [`Random::given`] writes them.
    pub fn text(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (name, value) in &self.constants {
            text = text.replace(&Random::given(name), value);
        }
        text.replace(['«', '»'], "")
    }
    pub fn group(&self, elements: &[Element], out: &mut String) {
        out.push_str("{ ");
        out.push_str(self.values.unwrap_or_default());
        for element in elements {
            self.element(element, out);
        }
        out.push_str("} ");
    }
    fn element(&self, element: &Element, out: &mut String) {
        match element {
            Element::Triples(text, alternatives) => {
                if self.has_alternatives {
                    return out.push_str(text);
                }
                for (place, text) in alternatives.iter().enumerate() {
                    out.push_str(if place > 0 { "UNION " } else { "" });
                    write!(out, "{{ {} {text}}} ", self.values.unwrap_or_default()).unwrap();
                }
            }
            Element::Group(group) => self.group(group, out),
            Element::Union(parts) => {
                for (place, part) in parts.iter().enumerate() {
                    out.push_str(if place > 0 { "UNION " } else { "" });
                    self.group(part, out);
                }
            }
            Element::Optional(group) => {
                out.push_str("OPTIONAL ");
                self.group(group, out);
            }
            Element::Minus(group) => {
                out.push_str("MINUS ");
                self.group(group, out);
            }
            Element::Filter(text, pattern) => {
                let mut inner = String::new();
                if let Some(pattern) = pattern {
                    self.group(pattern, &mut inner);
                }
                write!(out, "FILTER({}) ", text.replace("PATTERN", &inner)).unwrap();
            }
            Element::Bind(value, variable) => {
                write!(out, "BIND({value} AS {variable}) ").unwrap();
            }
            Element::Values(text) => out.push_str(text),
            Element::Select(select) => {
                out.push_str("{ SELECT ");
                out.push_str(if select.is_distinct { "DISTINCT " } else { "" });
                let variables = match &select.variables {
                    // `*` would have the variables of the added `VALUES`.
                    None if self.values.is_some() => {
                        let mut visible = BTreeSet::from(["?none".to_owned()]);
                        select
                            .group
                            .iter()
                            .for_each(|one| one.visible(&mut visible));
                        visible.into_iter().collect()
                    }
                    None => vec!["*".to_owned()],
                    Some(variables) => variables.clone(),
                };
                out.push_str(&variables.join(" "));
                for (value, variable) in &select.values {
                    write!(out, " ({} AS {variable})", self.text(value)).unwrap();
                }
                out.push(' ');
                self.group(&select.group, out);
                out.push_str(&self.text(&select.tail));
                out.push_str("} ");
            }
        }
    }
}

/// Makes patterns.
pub(super) struct Generator<'r> {
    pub random: &'r mut Random,
    /// The variables that patterns have.
    pub variables: Vec<String>,
    /// How many `BIND` there are.
    pub bound: usize,
    /// Whether values come from outside. `MINUS` is not allowed then.
    pub has_values: bool,
    pub has_paths: bool,
    /// Whether this is a pattern of an `EXISTS`.
    pub is_asked: bool,
    /// Which of the terms the graph has as a subject or an object.
    pub nodes: &'r [&'static str],
}
impl Generator<'_> {
    fn variable(&mut self) -> String {
        self.random.one(&self.variables)
    }
    fn node(&mut self) -> String {
        match self.random.below(8) {
            0 => self.random.one(&TERMS[..4]).to_owned(),
            _ => self.variable(),
        }
    }
    fn object(&mut self) -> String {
        match self.random.below(12) {
            0 | 1 => self.random.one(&TERMS).to_owned(),
            2 => {
                let property = self.random.one(&PROPERTIES[..2]);
                // "Any SPARQL triple pattern with a literal as subject will fail to match" (SPARQL
                // 1.2, 18.1.3). The other engine has an error instead for a triple term with one,
                // which an `EXISTS` hides.
                let subject = match self.is_asked {
                    true => self.random.one(&TERMS[..2]).to_owned(),
                    false => self.variable(),
                };
                format!("<<( {subject} {property} {} )>>", self.variable())
            }
            _ => self.variable(),
        }
    }
    /// The end of a path. "ALP(x:term, ppe)" of SPARQL 1.2, 18.5, always has `x`, and the other
    /// engine leaves it out where the graph does not have it. So such a term is not written.
    fn end(&mut self, term: String) -> String {
        let is_missing = TERMS.contains(&&*term) && !self.nodes.contains(&&*term);
        if is_missing { self.variable() } else { term }
    }
    fn triples(&mut self) -> Element {
        let mut text = String::new();
        let mut alternatives = vec![String::new()];
        for _ in 0..=self.random.below(3) {
            let (predicate, paths) = match self.random.below(10) {
                0 => (self.variable(), None),
                1..=3 if self.has_paths => {
                    let path = RandomPath::new(self.random, 2);
                    (path.text(), Some(path.alternatives()))
                }
                _ => (self.random.one(&PROPERTIES).to_owned(), None),
            };
            let (mut subject, mut object) = (self.node(), self.object());
            if paths.is_some() {
                subject = self.end(subject);
                object = self.end(object);
            }
            let paths = paths.unwrap_or_else(|| vec![predicate.clone()]);
            write!(text, "{subject} {predicate} {object} . ").unwrap();
            let longer = alternatives.iter().flat_map(|before| {
                let line = |path| format!("{before}{subject} {path} {object} . ");
                paths.iter().map(line).collect::<Vec<_>>()
            });
            alternatives = longer.collect();
        }
        Element::Triples(text, alternatives)
    }
    pub fn value(&mut self) -> String {
        let (a, b) = (self.variable(), self.variable());
        let term = self.random.one(&TERMS);
        match self.random.below(9) {
            0 => a,
            1 => term.to_owned(),
            2 => format!("({a} + 1)"),
            3 => format!("COALESCE({a}, {b}, {term})"),
            4 => format!("IF(BOUND({a}), {b}, {term})"),
            5 => format!("STR({a})"),
            6 => format!("MD5(STR({a}))"),
            7 => format!("SHA512({a})"),
            _ => format!("isIRI({a})"),
        }
    }
    fn condition(&mut self) -> String {
        let (a, b) = (self.variable(), self.variable());
        let term = self.random.one(&TERMS);
        match self.random.below(11) {
            0 => format!("BOUND({a})"),
            1 => format!("!BOUND({a})"),
            2 => format!("sameTerm({a}, {b})"),
            3 => format!("!sameTerm({a}, {term})"),
            4 => {
                let operator = self.random.one(&["<", "<=", ">", ">="]);
                format!(
                    "{a} {operator} {}",
                    self.random.one(&["2", "true", "false"])
                )
            }
            5 => format!("isIRI({a}) || {b} = 2"),
            6 => format!("isLITERAL({a}) && BOUND({b})"),
            7 => format!("COALESCE({a}, 2) = 2"),
            8 => format!("{a} + 1 = 2"),
            9 => "COALESCE(?never, true)".to_owned(),
            _ => format!("!sameTerm({a}, {b})"),
        }
    }
    /// A group with more filters, at any place in each group that is in it.
    pub fn filtered(&mut self, mut group: Vec<Element>) -> Vec<Element> {
        for element in &mut group {
            match element {
                Element::Group(inner) | Element::Optional(inner) | Element::Minus(inner) => {
                    *inner = self.filtered(std::mem::take(inner));
                }
                Element::Union(parts) => {
                    for part in parts {
                        *part = self.filtered(std::mem::take(part));
                    }
                }
                Element::Select(select) => {
                    select.group = self.filtered(std::mem::take(&mut select.group));
                }
                _ => {}
            }
        }
        for _ in 0..self.random.below(3) {
            let filter = Element::Filter(self.condition(), None);
            let place = self.random.below(group.len() + 1);
            group.insert(place, filter);
        }
        group
    }
    pub fn group(&mut self, depth: usize) -> Vec<Element> {
        let mut elements = Vec::new();
        // Later parts of this group can read what `BIND` made here.
        let known = self.variables.len();
        for _ in 0..self.random.below(4) {
            elements.push(match self.random.below(13) {
                0..=4 => self.triples(),
                5 if depth > 0 => Element::Group(self.group(depth - 1)),
                6 if depth > 0 => {
                    Element::Union(vec![self.group(depth - 1), self.group(depth - 1)])
                }
                7 | 8 if depth > 0 => Element::Optional(self.group(depth - 1)),
                9 if depth > 0 && !self.has_values => Element::Minus(self.group(depth - 1)),
                10 => {
                    let value = self.value();
                    let variable = format!("?n{}", self.bound);
                    self.bound += 1;
                    self.variables.push(variable.clone());
                    Element::Bind(value, variable)
                }
                11 => self.table(),
                12 if depth > 0 => self.select(depth),
                _ => self.filter(depth),
            });
        }
        self.variables.truncate(known);
        elements
    }
    fn table(&mut self) -> Element {
        let names = self.variables.iter().filter(|name| !name.starts_with("?t"));
        let names: Vec<_> = names
            .filter(|name| !name.starts_with("?n"))
            .cloned()
            .collect();
        let name = self.random.one(&names);
        let rows = (0..self.random.below(4)).map(|_| {
            if self.random.is_one_of(4) {
                "UNDEF".to_owned()
            } else {
                self.random.one(&TERMS[..9]).to_owned()
            }
        });
        let rows: Vec<_> = rows.collect();
        Element::Values(format!("VALUES {name} {{ {} }} ", rows.join(" ")))
    }
    fn filter(&mut self, depth: usize) -> Element {
        if depth == 0 || self.random.is_one_of(2) {
            return Element::Filter(self.condition(), None);
        }
        // `MINUS` in an `EXISTS` is refused.
        let has_values = std::mem::replace(&mut self.has_values, true);
        let is_asked = std::mem::replace(&mut self.is_asked, true);
        let pattern = self.group(depth - 1);
        (self.has_values, self.is_asked) = (has_values, is_asked);
        let text = match self.random.below(4) {
            0 => format!("EXISTS PATTERN || {}", self.condition()),
            1 => "EXISTS PATTERN".to_owned(),
            _ => "NOT EXISTS PATTERN".to_owned(),
        };
        Element::Filter(text, Some(pattern))
    }
}
