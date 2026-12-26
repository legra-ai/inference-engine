//! Property paths as people read them, and as RDF.
use super::vocabulary as v;
use iri_rfc3987::Iri;
use shacl_structural_model::ShaclPath;
use std::fmt;

/// A path in the syntax of SPARQL, with full IRIs.
pub(crate) struct ReadablePath<'p>(pub &'p ShaclPath);
impl ReadablePath<'_> {
    /// How strongly the parts belong together.
    const fn strength(path: &ShaclPath) -> u8 {
        match path {
            ShaclPath::Alternative(_) => 0,
            ShaclPath::Sequence(_) => 1,
            ShaclPath::Inverse(_) => 2,
            ShaclPath::ZeroOrMore(_) | ShaclPath::OneOrMore(_) | ShaclPath::ZeroOrOne(_) => 3,
            ShaclPath::Predicate(_) => 4,
        }
    }
    fn write(path: &ShaclPath, least: u8, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let is_enclosed = Self::strength(path) < least;
        if is_enclosed {
            f.write_str("(")?;
        }
        match path {
            ShaclPath::Predicate(iri) => write!(f, "<{iri}>")?,
            ShaclPath::Sequence(parts) => Self::all(parts, "/", 2, f)?,
            ShaclPath::Alternative(parts) => Self::all(parts, "|", 1, f)?,
            ShaclPath::Inverse(path) => {
                f.write_str("^")?;
                Self::write(path, 3, f)?;
            }
            ShaclPath::ZeroOrMore(path) => {
                Self::write(path, 4, f)?;
                f.write_str("*")?;
            }
            ShaclPath::OneOrMore(path) => {
                Self::write(path, 4, f)?;
                f.write_str("+")?;
            }
            ShaclPath::ZeroOrOne(path) => {
                Self::write(path, 4, f)?;
                f.write_str("?")?;
            }
        }
        if is_enclosed {
            f.write_str(")")?;
        }
        Ok(())
    }
    fn all(
        parts: &[ShaclPath],
        between: &str,
        least: u8,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        for (place, part) in parts.iter().enumerate() {
            if place > 0 {
                f.write_str(between)?;
            }
            Self::write(part, least, f)?;
        }
        Ok(())
    }
}
impl fmt::Display for ReadablePath<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Self::write(self.0, 0, f)
    }
}

/// A term of the statements that a path consists of.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum PathNode {
    Iri(Iri<String>),
    /// A term of RDF or SHACL.
    Known(&'static str),
    /// A blank node, by its number in the path.
    Blank(usize),
}
/// A path as RDF.
pub(crate) struct PathStatements {
    /// What stands for the path.
    pub path: PathNode,
    // bounded: by the parts of one path.
    pub statements: Vec<(usize, &'static str, PathNode)>,
    nodes: usize,
}
impl PathStatements {
    pub fn of(path: &ShaclPath) -> Self {
        let mut found = Self {
            path: PathNode::Known(v::NIL),
            statements: Vec::new(),
            nodes: 0,
        };
        found.path = found.node(path);
        found
    }
    fn node(&mut self, path: &ShaclPath) -> PathNode {
        match path {
            ShaclPath::Predicate(iri) => PathNode::Iri(iri.clone()),
            ShaclPath::Sequence(parts) => self.list(parts),
            ShaclPath::Alternative(parts) => {
                let node = self.blank();
                let list = self.list(parts);
                self.state(node, v::ALTERNATIVE, list)
            }
            ShaclPath::Inverse(path) => self.of_one(v::INVERSE, path),
            ShaclPath::ZeroOrMore(path) => self.of_one(v::ZERO_OR_MORE, path),
            ShaclPath::OneOrMore(path) => self.of_one(v::ONE_OR_MORE, path),
            ShaclPath::ZeroOrOne(path) => self.of_one(v::ZERO_OR_ONE, path),
        }
    }
    fn of_one(&mut self, property: &'static str, path: &ShaclPath) -> PathNode {
        let node = self.blank();
        let path = self.node(path);
        self.state(node, property, path)
    }
    fn list(&mut self, parts: &[ShaclPath]) -> PathNode {
        let first = self.nodes;
        self.nodes += parts.len();
        for (place, part) in parts.iter().enumerate() {
            let member = self.node(part);
            self.state(first + place, v::FIRST, member);
            let rest = match place + 1 == parts.len() {
                true => PathNode::Known(v::NIL),
                false => PathNode::Blank(first + place + 1),
            };
            self.state(first + place, v::REST, rest);
        }
        PathNode::Blank(first)
    }
    const fn blank(&mut self) -> usize {
        self.nodes += 1;
        self.nodes - 1
    }
    fn state(&mut self, node: usize, property: &'static str, value: PathNode) -> PathNode {
        self.statements.push((node, property, value));
        PathNode::Blank(node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_written_with_the_brackets_that_it_needs() {
        let iri = |name: &str| ShaclPath::Predicate(Iri::parse(name).unwrap().into());
        let [a, b] = ["urn:a", "urn:b"].map(iri);
        let either = ShaclPath::Alternative(vec![a.clone(), ShaclPath::Inverse(Box::new(b))]);
        let path = ShaclPath::Sequence(vec![
            ShaclPath::ZeroOrMore(Box::new(either)),
            ShaclPath::Inverse(Box::new(ShaclPath::OneOrMore(Box::new(a)))),
        ]);
        let shown = ReadablePath(&path).to_string();
        assert_eq!(shown, "(<urn:a>|^<urn:b>)*/^<urn:a>+");
        let written = PathStatements::of(&path);
        assert_eq!(written.path, PathNode::Blank(0));
        assert_eq!(written.statements.len(), 4 + 1 + (1 + 4) + 1 + 2);
    }
}
